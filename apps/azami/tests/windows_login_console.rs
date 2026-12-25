#![cfg(all(windows, target_env = "msvc"))]

use winsafe::{HINSTANCE, IdStr, RtStr, co};

#[test]
fn login_action_does_not_allocate_a_console() {
    // The scheduler runs the same executable as the interactive CLI. It
    // cannot pass process creation flags to an Exec action.
    let executable = HINSTANCE::LoadLibrary(env!("CARGO_BIN_EXE_azami")).unwrap();
    let resource = executable
        .FindResource(IdStr::Id(1), RtStr::Rt(co::RT::MANIFEST))
        .expect("the login executable must have an application manifest");
    let resource_bytes = executable.LoadResource(&resource).unwrap();
    let manifest =
        std::str::from_utf8(executable.LockResource(&resource, &resource_bytes).unwrap()).unwrap();
    assert!(
        manifest.contains("http://schemas.microsoft.com/SMI/2024/WindowsSettings")
            && manifest.contains("consoleAllocationPolicy")
            && manifest.contains(">detached</"),
        "the login executable is missing its console allocation policy"
    );
}
