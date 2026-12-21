use super::*;

pub(super) fn height(geometry: &Mesh, look: lighting::Look) -> Option<f32> {
    if look.planar == Some(false) || look.specular() == Reflections::Off {
        return None;
    }
    if let Some(y) = geometry.pond {
        return Some(y);
    }
    if look.planar != Some(true) {
        return None;
    }
    // Existing scenes have a single sea before the smaller cascade pools.
    geometry.data.as_chunks::<120>().0.iter().find_map(|face| {
        let number = |offset| f32::from_ne_bytes(face[offset..offset + 4].try_into().unwrap());
        let y = number(4);
        [0, 40, 80]
            .into_iter()
            .all(|start| {
                number(start + 36) == crate::mesh::WATER
                    && number(start + 16) > 0.99
                    && number(start + 4) == y
            })
            .then_some(y)
    })
}
pub(super) fn flip(lens: Lens, height: f32) -> Lens {
    let flip = |p: V| V(p.0, -p.1, p.2);
    Lens {
        eye: flip(lens.eye) + V(0., 2. * height, 0.),
        right: flip(lens.right),
        up: flip(lens.up),
        forward: flip(lens.forward),
        ..lens
    }
}

pub(super) struct Targets {
    scene: TextureView,
    depth: TextureView,
    pub sample: BindGroup,
    size: Extent3d,
}
impl Targets {
    pub fn new(device: &Device, size: Extent3d, main: &RenderPipeline) -> Self {
        let size = Extent3d {
            width: size.width.div_ceil(2),
            height: size.height.div_ceil(2),
            ..size
        };
        let scene = attachment(device, size, post::HDR, 1, TextureUsages::TEXTURE_BINDING)
            .create_view(&Default::default());
        let depth = attachment(device, size, DEPTH, 1, TextureUsages::empty())
            .create_view(&Default::default());
        let sample = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Water reflection"),
            layout: &main.get_bind_group_layout(1),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(&scene),
            }],
        });
        Self {
            scene,
            depth,
            sample,
            size,
        }
    }
}
pub(super) struct Mirror {
    pub y: f32,
    pub targets: Targets,
    pub uniform: Buffer,
    pub pipeline: RenderPipeline,
    pub group: BindGroup,
}
impl Mirror {
    pub fn record(&self) -> Value {
        let size = self.targets.size;
        json!({"height_m":self.y,"size":[size.width,size.height],
            "attachment_bytes":u64::from(size.width)*u64::from(size.height)*12})
    }
    pub fn draw(
        &self,
        encoder: &mut CommandEncoder,
        root: &Buffer,
        count: u32,
        actors: &crate::rig::Geometry,
        pages: &super::pages::Cache,
        grove: Option<&super::canopy::Grove>,
    ) {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("Mirrored scenery and actors"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &self.targets.scene,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &self.targets.depth,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(1.),
                    store: StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        // The main camera culled detail pages before this pass. Use the same
        // complete base as the sun and indirect light passes for this view.
        pass.set_vertex_buffer(0, root.slice(..));
        pass.draw(3..count, 0..1);
        pages.draw(&mut pass, None);
        pass.set_vertex_buffer(0, actors.buffer.slice(..));
        pass.draw(0..actors.count, 0..1);
        pass.set_vertex_buffer(0, root.slice(..));
        pass.draw(0..3, 0..1);
        if let Some(g) = grove {
            g.mirror(&mut pass);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Camera, View, X, Y, Z};
    #[test]
    fn projection_is_exact_for_the_plane_and_moving_geometry() {
        let y = 0.72;
        let camera = Camera::new(View::Free).lens(V::default(), V::default(), 1.45);
        let mirrored = flip(camera, y);
        let same = flip(mirrored, y);
        assert!((same.eye - camera.eye).length() < 1e-5);
        assert_eq!(same.forward, camera.forward);
        for h in [0., 0.52, 2.7] {
            let (a, b) = camera.project(V(-2., y - h, -7.)).unwrap();
            let (u, v) = mirrored.project(V(-2., y + h, -7.)).unwrap();
            assert!((a - u).abs() < 1e-5 && (b - v).abs() < 1e-5);
        }
        let mut m = Mesh::default();
        let mut look = lighting::Look::default();
        m.tri([X, Y, Z], Y, 0, crate::mesh::WATER);
        assert!(height(&m, look).is_none());
        look.planar = Some(true);
        assert!(height(&m, look).is_none());
        m.tri([X + Y, Y, Z + Y], Y, 0, crate::mesh::WATER);
        assert_eq!(height(&m, look), Some(1.));
        m.pond = Some(y);
        assert_eq!(height(&m, look), Some(y));
        look.planar = Some(false);
        assert!(height(&m, look).is_none());
    }
}
