use super::RATE;
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    slice,
    sync::Arc,
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0},
        Media::{
            Audio::{
                AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                DEVICE_STATE, EDataFlow, ERole, IAudioClient, IAudioClock, IAudioRenderClient,
                IMMDevice, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
                MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
            },
            Multimedia::WAVE_FORMAT_IEEE_FLOAT,
        },
        System::{
            Com::{
                CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
                CoUninitialize,
            },
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            Threading::{CreateEventW, SetEvent, WaitForMultipleObjects},
        },
        UI::Shell::PropertiesSystem::PROPERTYKEY,
    },
    core::{PCWSTR, Result, implement},
};

pub struct Event(OwnedHandle);

impl Event {
    pub fn once() -> io::Result<Self> {
        Self::new(false)
    }
    pub fn lasting() -> io::Result<Self> {
        Self::new(true)
    }
    fn new(lasting: bool) -> io::Result<Self> {
        // SAFETY: Creates an event, which belongs to the caller.
        unsafe {
            let raw = CreateEventW(None, lasting, false, None)?;
            Ok(Self(OwnedHandle::from_raw_handle(raw.0)))
        }
    }
    pub fn set(&self) {
        // SAFETY: The event lives as long as its owner.
        let _ = unsafe { SetEvent(self.raw()) };
    }
    fn raw(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }
}

pub fn wait<const N: usize>(events: [&Event; N], rest: Duration) -> Option<usize> {
    let rest = rest.as_millis() as u32;
    // SAFETY: The events live through the call.
    let woken = unsafe { WaitForMultipleObjects(&events.map(Event::raw), false, rest) };
    let at = woken.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
    (at < N).then_some(at)
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Balances the successful CoInitializeEx of this thread.
        unsafe { CoUninitialize() };
    }
}

#[implement(IMMNotificationClient)]
struct Listener(Arc<Event>);

impl IMMNotificationClient_Impl for Listener_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if (flow, role) == (eRender, eConsole) {
            self.0.set()
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

pub struct Outputs {
    list: IMMDeviceEnumerator,
    listener: IMMNotificationClient,
    _com: Apartment,
}

impl Outputs {
    pub fn new(changed: Arc<Event>) -> Result<Self> {
        // SAFETY: The thread enters COM before its first object. Every object
        // is gone before the apartment, which is the last field.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let _com = Apartment;
            let listener = Listener(changed).into();
            let list: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            list.RegisterEndpointNotificationCallback(&listener)?;
            Ok(Self {
                list,
                listener,
                _com,
            })
        }
    }
    fn default(&self) -> Result<IMMDevice> {
        // SAFETY: A plain query on a live object.
        unsafe { self.list.GetDefaultAudioEndpoint(eRender, eConsole) }
    }
    pub fn open(&self) -> Result<Device> {
        Device::open(&self.default()?)
    }
    pub fn replaces(&self, device: &Device) -> bool {
        let id = self.default().and_then(|d| id(&d));
        !id.is_ok_and(|id| id == device.id)
    }
}

impl Drop for Outputs {
    fn drop(&mut self) {
        // SAFETY: The same live listener as in `new`, and not from a callback.
        let _ = unsafe {
            self.list
                .UnregisterEndpointNotificationCallback(&self.listener)
        };
    }
}

fn id(device: &IMMDevice) -> Result<Vec<u16>> {
    // SAFETY: The text ends with a zero and belongs to the caller.
    unsafe {
        let text = device.GetId()?;
        let id = text.as_wide().to_vec();
        CoTaskMemFree(Some(text.0.cast()));
        Ok(id)
    }
}

const FORMAT: WAVEFORMATEX = WAVEFORMATEX {
    wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
    nChannels: 2,
    nSamplesPerSec: RATE,
    nAvgBytesPerSec: RATE * 8,
    nBlockAlign: 8,
    wBitsPerSample: 32,
    cbSize: 0,
};

pub struct Device {
    client: IAudioClient,
    door: IAudioRenderClient,
    clock: IAudioClock,
    pub ready: Event,
    pub size: u32,
    pub delay: u32,
    beat: u64,
    id: Vec<u16>,
}

impl Device {
    fn open(device: &IMMDevice) -> Result<Self> {
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        let (ready, id) = (Event::once()?, id(device)?);
        // SAFETY: The format and the event live through the calls. The event is
        // a later field than the client, so that it outlives the stream.
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, &FORMAT, None)?;
            client.SetEventHandle(ready.raw())?;
            let clock: IAudioClock = client.GetService()?;
            let told = client.GetStreamLatency()? * i64::from(RATE) / 10_000_000;
            Ok(Self {
                door: client.GetService()?,
                size: client.GetBufferSize()?,
                // Many drivers tell none, but Windows itself takes some 20 ms.
                delay: told.clamp(i64::from(RATE / 50), i64::from(RATE)) as u32,
                beat: clock.GetFrequency()?.max(1),
                clock,
                client,
                ready,
                id,
            })
        }
    }
    pub fn start(&self) -> Result<()> {
        // SAFETY: The stream is initialized and has its event.
        unsafe { self.client.Start() }
    }
    pub fn free(&self) -> Result<u32> {
        // SAFETY: A plain query on a live stream.
        let left = unsafe { self.client.GetCurrentPadding()? };
        Ok(self.size.saturating_sub(left))
    }
    pub fn fill(&self, frames: u32, make: impl FnOnce(&mut [[f32; 2]])) -> Result<()> {
        if frames == 0 {
            return Ok(());
        }
        // SAFETY: The buffer holds as many frames of `FORMAT` as asked for and
        // is this thread's alone until its release. It is zeroed before use.
        unsafe {
            let at = self.door.GetBuffer(frames)?.cast::<[f32; 2]>();
            at.write_bytes(0, frames as usize);
            make(slice::from_raw_parts_mut(at, frames as usize));
            self.door.ReleaseBuffer(frames, 0)
        }
    }
    pub fn played(&self) -> Result<Option<u64>> {
        let (mut at, mut when, mut now, mut beat) = (0, 0, 0, 0);
        // SAFETY: Every output is a live word of its own.
        unsafe {
            self.clock.GetPosition(&mut at, Some(&mut when))?;
            QueryPerformanceCounter(&mut now)?;
            QueryPerformanceFrequency(&mut beat)?;
        }
        let rate = u128::from(RATE);
        let now = now as u128 * 10_000_000 / beat as u128;
        let since = now.saturating_sub(when.into()) * rate / 10_000_000;
        let heard = u128::from(at) * rate / u128::from(self.beat) + since;
        Ok((at > 0).then_some(heard as u64))
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: Only this thread uses the stream.
        let _ = unsafe { self.client.Stop() };
    }
}
