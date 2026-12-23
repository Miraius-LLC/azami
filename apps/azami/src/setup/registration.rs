//! Guide setup callers to the standalone Node registration command.

use azami_cli::{EnrollmentFailure, Failure};

pub(super) fn command() -> Result<Option<String>, Failure> {
    let configuration = crate::LocalWorkerConfiguration::load()?;
    let settings = configuration.resolve()?;
    let Some(origin) = settings.server_url.as_ref() else {
        return Ok(Some(crate::code_enrollment::registration_command(
            "SERVER", false,
        )));
    };
    let origin = origin.value.origin().ascii_serialization();
    if !origin.starts_with("https://") {
        return Err(Failure::Enrollment {
            error: EnrollmentFailure::HttpsRequired,
            next: "azami setup --help".into(),
        });
    }
    crate::code_enrollment::check_setup_registration(&origin)?;
    match crate::enrolled_worker_client(&origin, settings.unary_deadline_ms.value.get()) {
        Ok(_) => Ok(None),
        Err(Failure::WorkerEnrollmentMissing) => Ok(Some(
            crate::code_enrollment::registration_command(&origin, false),
        )),
        Err(error) => Err(error),
    }
}
