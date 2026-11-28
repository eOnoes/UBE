use std::sync::{Arc, Mutex};

/// Latches the first device-level failure without panicking in a backend callback.
#[derive(Clone, Default)]
pub(crate) struct GpuFailure(Arc<Mutex<Option<String>>>);
impl GpuFailure {
    fn record(&self, message: String) {
        let mut slot = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        if slot.is_none() {
            *slot = Some(message);
        }
    }
    pub fn message(&self) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }
    pub fn install(device: &wgpu::Device) -> Self {
        let failure = Self::default();
        let errors = failure.clone();
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            tracing::error!(%error,"GPU validation error");
            errors.record(error.to_string());
        }));
        let lost = failure.clone();
        device.set_device_lost_callback(move |reason, message| {
            if reason == wgpu::DeviceLostReason::Destroyed {
                return;
            }
            tracing::error!(?reason,%message,"GPU device lost");
            lost.record(format!("device lost ({reason:?}): {message}"));
        });
        failure
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_failure_survives_later_reports() {
        let f = GpuFailure::default();
        f.record("first".into());
        f.record("second".into());
        assert_eq!(f.message().as_deref(), Some("first"));
    }
    #[test]
    #[ignore = "requires a DX12 adapter; run explicitly during native acceptance"]
    fn uncaptured_validation_error_is_reported_without_a_panic() {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::DX12;
        let instance = wgpu::Instance::new(desc);
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .unwrap();
        let (device, _) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let failure = GpuFailure::install(&device);
        let _invalid = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("intentional audit validation error"),
            size: 4,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::UNIFORM,
            mapped_at_creation: false,
        });
        assert!(failure.message().is_some());
    }
}
