//! The Vulkan renderer probe's pure parts, host-testable: which adapters may
//! run Vulkan.

/// Imagination's vendor id. PowerVR Vulkan drivers SIGSEGV inside
/// vkQueueSubmit on a fresh surface's first frame (3.1.0 Play reports,
/// vulkan.powervr.so and the sp9863a GE8322).
pub const IMAGINATION_VENDOR_ID: u32 = 0x1010;

/// One enumerated Vulkan adapter, as much as the choice needs.
#[derive(Clone, Debug)]
pub struct AdapterSummary {
    pub vendor: u32,
    /// Not a CPU (software) adapter.
    pub hardware: bool,
    pub name: String,
}

/// What the Vulkan loader offers this device.
#[derive(Debug, PartialEq, Eq)]
pub enum VulkanAdapter {
    /// A hardware adapter outside the deny list.
    Usable,
    /// No hardware adapter.
    Missing,
    /// Hardware adapters, all from a denied vendor, the first one's name.
    Denied(String),
}

fn vendor_denied(vendor: u32) -> bool {
    vendor == IMAGINATION_VENDOR_ID
}

pub fn classify_vulkan_adapters(adapters: &[AdapterSummary]) -> VulkanAdapter {
    let mut hardware = adapters.iter().filter(|adapter| adapter.hardware);
    let Some(first) = hardware.next() else {
        return VulkanAdapter::Missing;
    };
    if !vendor_denied(first.vendor) || hardware.any(|adapter| !vendor_denied(adapter.vendor)) {
        VulkanAdapter::Usable
    } else {
        VulkanAdapter::Denied(first.name.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(vendor: u32, hardware: bool) -> AdapterSummary {
        AdapterSummary {
            vendor,
            hardware,
            name: format!("adapter {vendor:#x}"),
        }
    }

    const MALI: u32 = 0x13b5;

    #[test]
    fn a_powervr_adapter_alone_is_denied() {
        assert_eq!(
            classify_vulkan_adapters(&[adapter(IMAGINATION_VENDOR_ID, true)]),
            VulkanAdapter::Denied("adapter 0x1010".to_owned())
        );
    }

    #[test]
    fn another_vendor_beside_powervr_is_usable() {
        let adapters = [adapter(IMAGINATION_VENDOR_ID, true), adapter(MALI, true)];
        assert_eq!(classify_vulkan_adapters(&adapters), VulkanAdapter::Usable);
    }

    #[test]
    fn a_cpu_adapter_alone_is_missing() {
        assert_eq!(
            classify_vulkan_adapters(&[adapter(0x10005, false)]),
            VulkanAdapter::Missing
        );
    }

    #[test]
    fn a_mali_adapter_is_usable() {
        assert_eq!(
            classify_vulkan_adapters(&[adapter(MALI, true)]),
            VulkanAdapter::Usable
        );
    }
}
