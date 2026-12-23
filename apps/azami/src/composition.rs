//! Composition of the executable's optional host adapter.

pub(super) fn hook_target() -> Option<String> {
    #[cfg(feature = "bundled-herdr")]
    {
        azami_plugin_herdr::hook_target()
    }
    #[cfg(not(feature = "bundled-herdr"))]
    {
        None
    }
}
