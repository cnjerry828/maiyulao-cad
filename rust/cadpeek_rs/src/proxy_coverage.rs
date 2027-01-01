//! Source graphics and visible recovery are different questions. Count each top-level
//! opaque object once during the active-layout walk, never by subtracting unrelated
//! document-wide probe or enabler counts.
use serde::Serialize;

#[derive(Debug, Default, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct ProxyCoverage {
    pub total: usize,
    pub embedded: usize,
    pub native_without_embedded: usize,
    pub dxf_without_embedded: usize,
    pub unresolved: usize,
    /// Subset of native_without_embedded. Display evidence, not measurement certification.
    pub heuristic_native: usize,
    #[serde(skip)]
    pub(crate) proprietary_seen: usize,
    #[serde(skip)]
    pub(crate) unresolved_unknown: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Recovery {
    Embedded,
    Native { heuristic: bool },
    Dxf,
    Missing,
}

impl ProxyCoverage {
    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    pub(crate) fn record(&mut self, recovery: Recovery, proprietary: bool, unknown: bool) {
        self.total += 1;
        self.proprietary_seen += usize::from(proprietary);
        match recovery {
            Recovery::Embedded => self.embedded += 1,
            Recovery::Dxf => self.dxf_without_embedded += 1,
            Recovery::Native { heuristic } => {
                self.native_without_embedded += 1;
                self.heuristic_native += usize::from(heuristic);
            }
            Recovery::Missing => {
                self.unresolved += 1;
                self.unresolved_unknown += usize::from(unknown && !proprietary);
            }
        }
    }

    /// Retain a header-only marker when there is no matching object to evaluate.
    /// Known proprietary objects on another sheet do not incriminate this layout.
    pub(crate) fn marker_only(&self, probe: &crate::ProbeInfo) -> bool {
        probe.tianzheng_suspected
            && probe.tianzheng_custom_entities == 0
            && self.proprietary_seen == 0
    }
}
