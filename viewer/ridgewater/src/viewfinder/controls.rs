use super::*;
use winit::{
    event::{ElementState, MouseButton, MouseScrollDelta},
    keyboard::{KeyCode, PhysicalKey},
};

fn key(code: KeyCode) -> Option<Action> {
    use Action::*;
    Some(match code {
        KeyCode::ArrowLeft => Previous,
        KeyCode::ArrowRight => Next,
        KeyCode::Home => First,
        KeyCode::End => Last,
        KeyCode::Tab => Cycle,
        KeyCode::KeyB => Back,
        KeyCode::KeyT => Track,
        KeyCode::KeyF => Change,
        KeyCode::KeyA => OrbitLeft,
        KeyCode::KeyD => OrbitRight,
        KeyCode::KeyW => Higher,
        KeyCode::KeyS => Lower,
        KeyCode::KeyQ => Wider,
        KeyCode::KeyE => Closer,
        KeyCode::KeyC => Reset,
        KeyCode::Space => Shutter,
        KeyCode::Backspace => Undo,
        KeyCode::KeyR => Restart,
        _ => return None,
    })
}

impl Finder<'_> {
    pub(super) fn input(&mut self, event: &ActiveEventLoop, message: WindowEvent) -> Result<()> {
        if self.tour.is_some() {
            return Ok(());
        }
        let action = match message {
            WindowEvent::CloseRequested => {
                event.exit();
                return Ok(());
            }
            WindowEvent::Focused(active) => {
                self.active = active;
                self.dirty = true;
                return Ok(());
            }
            WindowEvent::Occluded(v) => {
                self.covered = v;
                self.dirty = true;
                return Ok(());
            }
            WindowEvent::RedrawRequested => {
                self.dirty = true;
                return Ok(());
            }
            WindowEvent::Resized(size) => {
                self.minimized = size.width == 0 || size.height == 0;
                self.dirty = true;
                return Ok(());
            }
            WindowEvent::ScaleFactorChanged {
                mut inner_size_writer,
                ..
            } => {
                let [w, h] = self.trip.camera.size;
                inner_size_writer.request_inner_size(PhysicalSize::new(w, h))?;
                self.dirty = true;
                return Ok(());
            }
            _ if !self.active || self.minimized || self.covered => return Ok(()),
            WindowEvent::KeyboardInput {
                event: k,
                is_synthetic: false,
                ..
            } if k.state == ElementState::Pressed => {
                let PhysicalKey::Code(code) = k.physical_key else {
                    return Ok(());
                };
                match code {
                    KeyCode::Escape if !k.repeat => {
                        if self.help {
                            self.help = false;
                            self.dirty = true
                        } else {
                            event.exit()
                        }
                        return Ok(());
                    }
                    KeyCode::KeyH if !k.repeat => {
                        self.help = !self.help;
                        self.dirty = true;
                        return Ok(());
                    }
                    _ if self.help => return Ok(()),
                    KeyCode::Enter if !k.repeat => {
                        if self.trip.complete() {
                            self.print = true;
                            event.exit()
                        } else {
                            self.hint = Some("FINISH THE TRAIL");
                            self.dirty = true;
                        }
                        return Ok(());
                    }
                    _ => {
                        let Some(command) = key(code) else {
                            return Ok(());
                        };
                        if k.repeat
                            && !matches!(
                                command,
                                Action::Next
                                    | Action::Previous
                                    | Action::Higher
                                    | Action::Lower
                                    | Action::Closer
                                    | Action::Wider
                                    | Action::OrbitLeft
                                    | Action::OrbitRight
                            )
                        {
                            return Ok(());
                        }
                        command
                    }
                }
            }
            _ if self.help => return Ok(()),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button,
                ..
            } => match button {
                MouseButton::Left => Action::Shutter,
                MouseButton::Right => Action::Reset,
                _ => return Ok(()),
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                if amount == 0. {
                    return Ok(());
                }
                if amount > 0. {
                    Action::Closer
                } else {
                    Action::Wider
                }
            }
            _ => return Ok(()),
        };
        if self.trip.at_limit() {
            self.hint = Some("LIMIT   ESC TO SAVE");
        } else {
            self.hint = None;
            self.trip.act(action)?;
        }
        self.dirty = true;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn field_controls_have_independent_shutter_undo_and_navigation() {
        assert_eq!(key(KeyCode::Space), Some(Action::Shutter));
        assert_eq!(key(KeyCode::Backspace), Some(Action::Undo));
        assert_eq!(key(KeyCode::KeyT), Some(Action::Track));
        assert_eq!(key(KeyCode::KeyF), Some(Action::Change));
        assert_eq!(key(KeyCode::Enter), None);
    }
}
