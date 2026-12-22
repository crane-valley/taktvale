//! Cached instance data and per-view draw selection for a single forest site.
use super::*;

struct Frustum {
    lens: Lens,
    slope: [f32; 2],
    sphere_scale: [f32; 2],
    planes: [(V, f32); 4],
}

impl Frustum {
    fn new(lens: Lens) -> Self {
        let x = lens.aspect / lens.focal;
        let y = 1. / lens.focal;
        let h = lens.forward * x;
        let v = lens.forward * y;
        Self {
            lens,
            slope: [x, y],
            sphere_scale: [(1. + x * x).sqrt(), (1. + y * y).sqrt()],
            planes: [h + lens.right, h - lens.right, v + lens.up, v - lens.up]
                .map(|normal| (normal, normal.length())),
        }
    }

    fn visible(&self, c: V, pose: Instance, ext: V, r: f32) -> bool {
        let p = c - self.lens.eye;
        let z = p.dot(self.lens.forward);
        z > -r
            && p.dot(self.lens.right).abs() <= z * self.slope[0] + r * self.sphere_scale[0]
            && p.dot(self.lens.up).abs() <= z * self.slope[1] + r * self.sphere_scale[1]
            && (r < 1.2 || self.in_view(p, pose, ext))
    }

    // A tall trunk can touch the sphere frustum even when every branch is behind us.
    fn in_view(&self, rel: V, pose: Instance, ext: V) -> bool {
        let margin = if matches!(pose.kind, 2 | 3) {
            0.98
        } else {
            0.26
        };
        self.planes.iter().all(|&(plane, length)| {
            let span = plane.dot(pose.basis[0]).abs() * ext.0
                + plane.dot(pose.basis[1]).abs() * ext.1
                + plane.dot(pose.basis[2]).abs() * ext.2;
            rel.dot(plane) + span + margin * length >= 0.
        })
    }
}

// The distance scan skips full bounds and 64-byte records for rejected placements.
struct ScanPose {
    pos: [f32; 2],
    limit_squared: f32,
}

impl ScanPose {
    fn distance(&self, eye: V) -> Option<f32> {
        let dx = self.pos[0] - eye.0;
        let dz = self.pos[1] - eye.2;
        (dx * dx + dz * dz <= self.limit_squared).then(|| dx.hypot(dz))
    }
}

impl Selection {
    fn detail(&self, reach: f32) -> usize {
        if reach < self.high {
            0
        } else if reach < self.medium {
            1
        } else {
            2
        }
    }
}

struct PoseBounds {
    centre: V,
    radius: f32,
    scale: f32,
    divisor: f32,
}

struct PreparedModel {
    scan: Vec<ScanPose>,
    poses: Vec<PoseBounds>,
    bytes: Vec<[u8; INSTANCE_BYTES]>,
}

pub(super) struct PreparedSite {
    // Keep the allocation identity while allowing the original site data to drop.
    site: std::sync::Weak<Site>,
    models: Vec<PreparedModel>,
}

impl PreparedSite {
    fn new(site: &Arc<Site>, lean: bool) -> Self {
        let mut encoded = Vec::with_capacity(INSTANCE_BYTES);
        let models = site
            .props
            .iter()
            .map(|(name, placements)| {
                let asset = &site.pack.index.models[name];
                let sel = selection(name, lean);
                let lo = crate::creek::scene::vec3(asset.min);
                let hi = crate::creek::scene::vec3(asset.max);
                let centre = (hi + lo) * 0.5;
                let radius = (hi - lo).length() * 0.5;
                let mut model = PreparedModel {
                    scan: Vec::with_capacity(placements.len()),
                    poses: Vec::with_capacity(placements.len()),
                    bytes: Vec::with_capacity(placements.len()),
                };
                for &pose in placements {
                    let scale = pose.basis[0].length();
                    let divisor = scale.clamp(0.34, 1.34);
                    let limit = sel.end * divisor + 0.001;
                    model.scan.push(ScanPose {
                        pos: [pose.pos.0, pose.pos.2],
                        limit_squared: limit * limit,
                    });
                    let max_scale = [scale, pose.basis[1].length(), pose.basis[2].length()]
                        .into_iter()
                        .fold(0., f32::max);
                    model.poses.push(PoseBounds {
                        centre: pose.transform(centre),
                        radius: radius * max_scale + 0.14,
                        scale,
                        divisor,
                    });
                    encoded.clear();
                    pose.write(&mut encoded);
                    model.bytes.push(
                        encoded
                            .as_slice()
                            .try_into()
                            .expect("forest instance stride"),
                    );
                }
                model
            })
            .collect();
        Self {
            site: Arc::downgrade(site),
            models,
        }
    }

    fn matches(&self, site: &Arc<Site>) -> bool {
        std::ptr::eq(self.site.as_ptr(), Arc::as_ptr(site))
    }
}

pub(super) type Batches = [[Vec<(usize, f32)>; 3]; 4];

fn append_copy(batch: &mut Vec<(usize, f32)>, bytes: &[[u8; INSTANCE_BYTES]], dst: &mut Vec<u8>) {
    dst.reserve(batch.len() * INSTANCE_BYTES);
    for (i, blend) in batch.drain(..) {
        dst.extend_from_slice(&bytes[i]);
        if blend != 0. {
            // Only style.w changes during a fade. Other passes reuse the original bytes.
            let at = dst.len() - 4;
            let kind = f32::from_ne_bytes(dst[at..].try_into().unwrap());
            dst[at..].copy_from_slice(&(kind + blend).to_ne_bytes());
        }
    }
}

impl<S: Storage> Core<S> {
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    pub(super) fn preload(&mut self, site: &Arc<Site>, eye: V) -> Result<()> {
        let prepared = PreparedSite::new(site, self.lean);
        for ((name, _), model) in site.props.iter().zip(&prepared.models) {
            let sel = selection(name, self.lean);
            // The first settled frame requires level zero only inside its exact
            // detail radius. Leave the wider streaming margin for later frames.
            if site.pack.index.models[name].levels.len() > 1
                && sel.high > 0.
                && model.scan.iter().zip(&model.poses).any(|(hot, bounds)| {
                    hot.distance(eye)
                        .is_some_and(|d| sel.detail(d / bounds.divisor) == 0)
                })
            {
                self.resident.request(site, name, 1, true, true)?;
            }
        }
        self.prepared = Some(prepared);
        Ok(())
    }

    pub(super) fn prepare(
        &mut self,
        site: &Arc<Site>,
        view: &Views,
        reflect: bool,
        settle: bool,
    ) -> Result<()> {
        self.frames += 1;
        let wait = settle || self.frames == 1;
        self.resident.begin(self.frames, wait)?;
        if self
            .prepared
            .as_ref()
            .is_none_or(|prepared| !prepared.matches(site))
        {
            self.prepared = Some(PreparedSite::new(site, self.lean));
        }
        let prepared = self.prepared.as_ref().unwrap();
        self.bytes.truncate(self.base);
        let scenery_triangles = self
            .scene
            .iter()
            .flat_map(|a| &a.0.pieces)
            .map(|piece| u64::from(piece.n / 3))
            .sum();
        for (index, p) in self.passes.iter_mut().enumerate() {
            p.draws.clear();
            p.counts = [0; 3];
            p.triangles = if index == MIRROR && !reflect {
                0
            } else {
                scenery_triangles
            };
        }
        let list = &mut self.batches;
        for batch in list.iter_mut().flatten() {
            batch.clear();
        }
        let main_frustum = Frustum::new(view.main);
        let mirror_frustum = reflect.then(|| Frustum::new(view.mirror));
        let shadow_cell_limit = 1.6 * view.texel(0);
        for ((name, placements), model) in site.props.iter().zip(&prepared.models) {
            let asset = &site.pack.index.models[name];
            let sel = selection(name, self.lean);
            let lo = crate::creek::scene::vec3(asset.min);
            let hi = crate::creek::scene::vec3(asset.max);
            let bounds = hi - lo;
            let extent = bounds * 0.5;
            let last = asset.levels.len() - 1;
            let mid = 1.min(last);
            let family = name.split('-').next().unwrap();
            // Only allow small debris to use a sub-footprint cluster here.
            // Larger landmarks retain their contact and silhouette geometry.
            let coarse_cell = match family {
                "stone" | "twig" | "root" => crate::forest_pack::cluster_cells(family).unwrap()[1],
                _ => f32::INFINITY,
            };
            // Only a successful request can be reused. A later placement can
            // still need a synchronous load or another attempt on a full channel.
            let mut top_resident = false;
            for (placement, hot) in model.scan.iter().enumerate() {
                let Some(distance) = hot.distance(view.main.eye) else {
                    continue;
                };
                let pose = placements[placement];
                let bounds = &model.poses[placement];
                let scale = bounds.scale;
                let reach = distance / bounds.divisor;
                if reach > sel.end {
                    continue;
                }
                let c = bounds.centre;
                let r = bounds.radius;
                let mut main = sel.detail(reach).min(last);
                if last > 0
                    && sel.high > 0.
                    && reach < sel.high + 2.8 / scale.max(0.4)
                    && !top_resident
                {
                    top_resident =
                        self.resident
                            .request(site, name, self.frames, wait, main == 0)?;
                    if !top_resident {
                        main = main.max(1);
                    }
                }
                if main_frustum.visible(c, pose, extent, r) {
                    let blend = sel.blend(main, last, reach);
                    list[MAIN][main].push((placement, blend));
                    if main < last && blend > 0. {
                        list[MAIN][main + 1].push((placement, 0.5 + blend));
                    }
                }

                let tree = matches!(pose.kind, 2 | 3);
                if let Some(frustum) = &mirror_frustum
                    && c.1 + r > 0.
                    && frustum.visible(c, pose, extent, r)
                    && (sel.casts || distance < 6.8)
                {
                    let level = if reach > 18. || (reach > 8. && pose.kind == 12) {
                        last
                    } else {
                        mid
                    };
                    list[MIRROR][level].push((placement, 0.));
                }
                if !sel.casts && distance >= 6.8 {
                    continue;
                }
                let sun = view.casters(c, pose, extent, r);
                if sun.near {
                    let top = reach < 3. && sel.casts && !matches!(pose.kind, 2 | 3);
                    // The tent filter spans four texels. Keep the coarse grid
                    // smaller than half that width along a model axis.
                    let level = if scale * coarse_cell < shadow_cell_limit {
                        last
                    } else if top {
                        main
                    } else if !tree && distance > 28. {
                        last
                    } else {
                        mid
                    };
                    list[NEAR][level].push((placement, 0.));
                }
                if sel.casts && sun.far {
                    let use_branches = tree
                        && views::reaches_walk(pose.pos, c + pose.basis[1] * extent.1, view.sun);
                    list[FAR][if use_branches { mid } else { last }].push((placement, 0.));
                }
            }
            for (pass, group) in self.passes.iter_mut().zip(list.iter_mut()) {
                for (level, items) in group.iter_mut().enumerate() {
                    if items.is_empty() {
                        continue;
                    }
                    let page = &asset.levels[level];
                    ensure!(
                        self.resident.pages.contains_key(&page.region.start),
                        "Missing resident level"
                    );
                    let first = (self.bytes.len() / INSTANCE_BYTES) as u32;
                    let count = items.len() as u32;
                    append_copy(items, &model.bytes, &mut self.bytes);
                    pass.draws.push(Draw {
                        key: page.region.start,
                        items: first..first + count,
                    });
                    pass.triangles += u64::from(count) * u64::from(page.triangles());
                    pass.counts[level] += count;
                }
            }
        }
        ensure!(
            self.resident.bytes <= self.resident.budget,
            "Forest detail budget exceeded"
        );
        ensure!(
            self.passes.iter().all(|p| p.triangles < 32_000_000),
            "Reduce local detail density"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_records_preserve_the_placement_and_only_blend_selected_copies() {
        let poses = [
            Instance::new(V(3., 5., 2.), 2.1, 0.8, 2),
            Instance::new(V(-1., -2., 4.), 0.4, 2., 8).colour(V(0.2, 0.8, 1.)),
        ];
        let cached = poses.map(|p| {
            let mut data = Vec::new();
            p.write(&mut data);
            data.try_into().unwrap()
        });
        let mut actual = vec![73; INSTANCE_BYTES];
        let mut expected = actual.clone();
        for blend in [0., 0.125, 0.247, 0.25] {
            let mut batch = vec![(1, blend), (0, 0.5 + blend), (0, 0.), (1, 0.)];
            for &(i, fade) in &batch {
                poses[i].write_blend(&mut expected, fade);
            }
            append_copy(&mut batch, &cached, &mut actual);
            assert!(batch.is_empty());
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn initial_detail_uses_the_settled_boundary_not_the_streaming_margin() {
        let scan = ScanPose {
            pos: [2., 5.],
            limit_squared: 100.,
        };
        let fir = selection("fir-0", false);
        let lean = selection("fir-0", true);
        let distance = scan.distance(V(2., 90., 10.5)).unwrap();
        assert_eq!(distance, 5.5);
        assert_eq!(fir.detail(distance / 0.5), 1);
        assert_eq!(fir.detail(distance / 0.6), 0);
        assert_eq!(lean.detail(distance / 0.6), 1);
        assert_eq!(selection("sapling-0", true).detail(0.), 1);
        assert!(scan.distance(V(11., 0., 10.)).is_none());
    }

    #[test]
    fn tall_rotated_trunks_require_a_box_intersection() {
        let lens = Lens {
            eye: V::default(),
            right: V(1., 0., 0.),
            up: V(0., 1., 0.),
            forward: V(0., 0., 1.),
            aspect: 1.,
            focal: 1.,
        };
        let frustum = Frustum::new(lens);
        let tree = Instance::new(V::default(), 0.65, 1., 2);
        let half = V(0.3, 8., 0.3);
        assert!(frustum.visible(V(0., 2., 2.), tree, half, 8.2));
        assert!(frustum.visible(V(3., 2., 2.), tree, half, 8.2));
        assert!(!frustum.visible(V(6., 2., 2.), tree, half, 8.2));
        assert!(!frustum.visible(V(0., 0., -11.), tree, half, 8.2));
    }
}
