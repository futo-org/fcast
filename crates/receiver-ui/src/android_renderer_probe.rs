//! The Vulkan renderer probe's pure parts, host-testable: which adapters may
//! run Vulkan, and when a graphics context arms and settles the probe.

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

/// Where a UI's graphics contexts stand against the probe.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ProbeEdge {
    /// No context, or the current one has drawn.
    Settled,
    /// A context came up and has not drawn yet.
    Armed,
}

/// What the probe file must record on a step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ProbeWrite {
    Arm,
    Settle,
}

/// Setup arms on every context, before its first submit. The first
/// AfterRendering past it settles: dodvg submits before that notification,
/// so a driver that dies in the submit leaves the probe armed.
pub(crate) fn probe_step(
    edge: ProbeEdge,
    state: &slint::RenderingState,
) -> (ProbeEdge, Option<ProbeWrite>) {
    match (edge, state) {
        (_, slint::RenderingState::RenderingSetup) => (ProbeEdge::Armed, Some(ProbeWrite::Arm)),
        (ProbeEdge::Armed, slint::RenderingState::AfterRendering) => {
            (ProbeEdge::Settled, Some(ProbeWrite::Settle))
        }
        _ => (edge, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::RenderingState;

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

    fn run(states: &[RenderingState]) -> Vec<ProbeWrite> {
        let mut edge = ProbeEdge::Settled;
        let mut writes = Vec::new();
        for state in states {
            let (next, write) = probe_step(edge, state);
            edge = next;
            writes.extend(write);
        }
        writes
    }

    #[test]
    fn a_launch_arms_then_settles_on_its_first_frame_only() {
        use RenderingState::*;
        let writes = run(&[
            RenderingSetup,
            BeforeRendering,
            AfterRendering,
            BeforeRendering,
            AfterRendering,
        ]);
        assert_eq!(writes, [ProbeWrite::Arm, ProbeWrite::Settle]);
    }

    #[test]
    fn a_resume_rearms_on_its_fresh_context() {
        use RenderingState::*;
        let writes = run(&[
            RenderingSetup,
            AfterRendering,
            RenderingTeardown,
            RenderingSetup,
            AfterRendering,
        ]);
        assert_eq!(
            writes,
            [
                ProbeWrite::Arm,
                ProbeWrite::Settle,
                ProbeWrite::Arm,
                ProbeWrite::Settle
            ]
        );
    }

    #[test]
    fn a_context_that_never_draws_stays_armed() {
        use RenderingState::*;
        let mut edge = ProbeEdge::Settled;
        for state in [
            RenderingSetup,
            AfterRendering,
            RenderingTeardown,
            RenderingSetup,
            BeforeRendering,
        ] {
            edge = probe_step(edge, &state).0;
        }
        assert_eq!(edge, ProbeEdge::Armed);
    }
}
