use std::{
    process::{Child, Output},
    thread,
    time::{Duration, Instant},
};

pub fn finish(mut child: Child) -> Output {
    let until = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            panic!("CLI did not finish after first-line input or cancellation");
        }
        thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}
