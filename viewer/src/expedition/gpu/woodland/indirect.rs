//! World-space terrain radiance. Only the fine layers need fresh sun and lamp samples.
use super::*;
pub(super) struct Transfer {
    targets: [TextureView; 3],
    inputs: [BindGroup; 3],
    side: u32,
}
impl Transfer {
    pub fn new(gpu: &Gpu, p: &Programs) -> Self {
        let d = &gpu.device;
        let side = if gpu.bounce == lighting::Bounce::Off {
            1
        } else if gpu.look.lean {
            128
        } else {
            256
        };
        let size = Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        };
        let targets = std::array::from_fn(|_| {
            attachment(d, size, HDR, 1, TextureUsages::TEXTURE_BINDING)
                .create_view(&Default::default())
        });
        let inputs = std::array::from_fn(|i| group(d, &p.transfer, &[tex(0, &targets[i])]));
        Self {
            targets,
            inputs,
            side,
        }
    }
    pub fn bytes(&self) -> u64 {
        u64::from(self.side) * u64::from(self.side) * 8 * 3
    }
    pub fn update(
        &self,
        cmd: &mut CommandEncoder,
        gpu: &Gpu,
        p: &Programs,
        view: &View,
        maps: &Surfaces,
    ) -> &BindGroup {
        if gpu.bounce == lighting::Bounce::Off {
            return &self.inputs[0];
        }
        for (i, pipeline) in [&p.ground, &p.gather, &p.return_light]
            .into_iter()
            .enumerate()
            .take(gpu.passes as usize + 1)
        {
            let mut pass = cmd.begin_render_pass(&RenderPassDescriptor {
                label: Some("Forest floor bounce"),
                color_attachments: &[colour(&self.targets[i], None)],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &view.group, &[]);
            pass.set_bind_group(1, &maps.maps["trail"], &[]);
            if i > 0 {
                pass.set_bind_group(2, &self.inputs[i - 1], &[]);
            }
            pass.draw(0..3, 0..1);
        }
        &self.inputs[gpu.passes as usize]
    }
}
