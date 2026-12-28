use crate::{Error, Result};
use std::{
    fmt,
    hash::{Hash, Hasher},
    marker::PhantomData,
    sync::atomic::{AtomicU32, Ordering},
};

/// Names one device for the life of the process, so that a handle kept across
/// a device loss can never name an object of the next device.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DeviceId(u32);

impl DeviceId {
    pub fn next() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(1);
        Self(COUNT.fetch_add(1, Ordering::Relaxed))
    }
}

pub trait Kind: 'static {
    const NAME: &'static str;
}

pub struct Handle<K> {
    index: u32,
    generation: u32,
    device: DeviceId,
    kind: PhantomData<fn() -> K>,
}

impl<K> Handle<K> {
    pub fn device(self) -> DeviceId {
        self.device
    }
    pub fn index(self) -> usize {
        self.index as usize
    }
}
impl<K> Clone for Handle<K> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<K> Copy for Handle<K> {}
impl<K> PartialEq for Handle<K> {
    fn eq(&self, other: &Self) -> bool {
        (self.index, self.generation, self.device) == (other.index, other.generation, other.device)
    }
}
impl<K> Eq for Handle<K> {}
impl<K> Hash for Handle<K> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.index, self.generation, self.device).hash(state)
    }
}
impl<K: Kind> fmt::Debug for Handle<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}#{}.{}@{}",
            K::NAME,
            self.index,
            self.generation,
            self.device.0
        )
    }
}

macro_rules! kinds {
    ($($alias:ident $kind:ident $name:literal),* $(,)?) => {$(
        #[derive(Clone, Copy)]
        pub enum $kind {}
        impl Kind for $kind {
            const NAME: &'static str = $name;
        }
        pub type $alias = Handle<$kind>;
    )*};
}
kinds! {
    Buffer BufferKind "buffer",
    Texture TextureKind "texture",
    GroupLayout GroupLayoutKind "group layout",
    Group GroupKind "group",
    Signature SignatureKind "signature",
    Pipeline PipelineKind "pipeline",
    ComputePipeline ComputePipelineKind "compute pipeline",
    Target TargetKind "target",
    Surface SurfaceKind "surface",
    Readback ReadbackKind "readback",
}

struct Entry<V> {
    generation: u32,
    value: Option<V>,
}

pub struct Pool<K, V> {
    device: DeviceId,
    entries: Vec<Entry<V>>,
    free: Vec<u32>,
    kind: PhantomData<fn() -> K>,
}

impl<K: Kind, V> Pool<K, V> {
    pub fn new(device: DeviceId) -> Self {
        Self {
            device,
            entries: vec![],
            free: vec![],
            kind: PhantomData,
        }
    }
    pub fn insert(&mut self, value: V) -> Handle<K> {
        let index = self.free.pop().unwrap_or_else(|| {
            self.entries.push(Entry {
                generation: 0,
                value: None,
            });
            self.entries.len() as u32 - 1
        });
        let entry = &mut self.entries[index as usize];
        entry.value = Some(value);
        Handle {
            index,
            generation: entry.generation,
            device: self.device,
            kind: PhantomData,
        }
    }
    fn check(&self, handle: Handle<K>) -> Result<usize> {
        let index = handle.index as usize;
        let alive = handle.device == self.device
            && self
                .entries
                .get(index)
                .is_some_and(|e| e.generation == handle.generation && e.value.is_some());
        if alive {
            Ok(index)
        } else {
            Err(Error::Stale(format!("{handle:?}")))
        }
    }
    pub fn get(&self, handle: Handle<K>) -> Result<&V> {
        let index = self.check(handle)?;
        Ok(self.entries[index].value.as_ref().unwrap())
    }
    pub fn get_mut(&mut self, handle: Handle<K>) -> Result<&mut V> {
        let index = self.check(handle)?;
        Ok(self.entries[index].value.as_mut().unwrap())
    }
    pub fn remove(&mut self, handle: Handle<K>) -> Result<V> {
        let index = self.check(handle)?;
        let entry = &mut self.entries[index];
        entry.generation = entry.generation.wrapping_add(1);
        self.free.push(index as u32);
        Ok(entry.value.take().unwrap())
    }
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.entries.iter().filter_map(|e| e.value.as_ref())
    }
    pub fn len(&self) -> usize {
        self.entries.len() - self.free.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reused_slot_rejects_the_old_handle() {
        let mut pool = Pool::<BufferKind, u8>::new(DeviceId::next());
        let old = pool.insert(1);
        assert_eq!(pool.remove(old).unwrap(), 1);
        let new = pool.insert(2);
        assert_eq!(old.index(), new.index());
        assert!(matches!(pool.get(old), Err(Error::Stale(_))));
        assert_eq!(*pool.get(new).unwrap(), 2);
    }

    #[test]
    fn a_handle_of_a_lost_device_names_nothing_on_the_next_one() {
        let mut lost = Pool::<BufferKind, u8>::new(DeviceId::next());
        let mut next = Pool::<BufferKind, u8>::new(DeviceId::next());
        let (old, new) = (lost.insert(1), next.insert(2));
        assert_ne!(old, new);
        assert!(next.get(old).is_err());
    }
}
