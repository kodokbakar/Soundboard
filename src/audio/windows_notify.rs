use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{PROPERTYKEY, RPC_E_CHANGED_MODE};
use windows::Win32::Media::Audio::{
    DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, eCapture, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::core::{PCWSTR, Result as WinResult, implement};

use super::protocol::AudioCommand;
use super::worker::WorkerMessage;

#[implement(IMMNotificationClient)]
struct NotificationClient {
    cmd_tx: Mutex<Sender<WorkerMessage>>,
    pending: Arc<AtomicBool>,
}

impl NotificationClient {
    fn notify(&self) {
        if !self.pending.swap(true, Ordering::AcqRel)
            && let Ok(tx) = self.cmd_tx.lock()
        {
            let _ = tx.send(WorkerMessage::Command(AudioCommand::OsDeviceChanged));
        }
    }
}

impl IMMNotificationClient_Impl for NotificationClient_Impl {
    fn OnDeviceStateChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _dwnewstate: DEVICE_STATE,
    ) -> WinResult<()> {
        self.notify();
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> WinResult<()> {
        self.notify();
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> WinResult<()> {
        self.notify();
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _pwstrdefaultdeviceid: &PCWSTR,
    ) -> WinResult<()> {
        if role == eConsole && (flow == eRender || flow == eCapture) {
            self.notify();
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _pwstrdeviceid: &PCWSTR, _key: &PROPERTYKEY) -> WinResult<()> {
        Ok(())
    }
}

pub(crate) struct DeviceWatcher {
    enumerator: Option<IMMDeviceEnumerator>,
    client: Option<IMMNotificationClient>,
    com_initialized: bool,
}

impl DeviceWatcher {
    pub(crate) fn new(
        cmd_tx: Sender<WorkerMessage>,
        pending: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let com_initialized = if hr.is_ok() {
            true
        } else if hr == RPC_E_CHANGED_MODE {
            false
        } else {
            return Err(format!("CoInitializeEx failed: {hr:?}"));
        };

        let enumerator: IMMDeviceEnumerator =
            match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
                Ok(enumerator) => enumerator,
                Err(err) => {
                    if com_initialized {
                        unsafe { CoUninitialize() };
                    }
                    return Err(format!(
                        "CoCreateInstance(MMDeviceEnumerator) failed: {err}"
                    ));
                }
            };

        let client: IMMNotificationClient = NotificationClient {
            cmd_tx: Mutex::new(cmd_tx),
            pending,
        }
        .into();

        if let Err(err) = unsafe { enumerator.RegisterEndpointNotificationCallback(&client) } {
            drop(client);
            drop(enumerator);
            if com_initialized {
                unsafe { CoUninitialize() };
            }
            return Err(format!(
                "RegisterEndpointNotificationCallback failed: {err}"
            ));
        }

        Ok(Self {
            enumerator: Some(enumerator),
            client: Some(client),
            com_initialized,
        })
    }
}

impl Drop for DeviceWatcher {
    fn drop(&mut self) {
        if let (Some(enumerator), Some(client)) = (self.enumerator.take(), self.client.take()) {
            let _ = unsafe { enumerator.UnregisterEndpointNotificationCallback(&client) };
            drop(client);
            drop(enumerator);
        }
        if self.com_initialized {
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn device_watcher_creates_and_drops_cleanly() {
        let (tx, _rx) = mpsc::channel();
        let pending = Arc::new(AtomicBool::new(false));
        let watcher = DeviceWatcher::new(tx, pending).expect("DeviceWatcher should initialize");
        drop(watcher);
    }
}
