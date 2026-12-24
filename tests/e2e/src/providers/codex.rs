use crate::{Member, Result, World};

pub async fn start(world: &World, name: &str) -> Result<Member> {
    let session = uuid::Uuid::new_v4().to_string();
    world
        .member(
            name,
            &world.root().join("bin/azami"),
            &["agent", "create", "codex", "--", "resume", &session],
            &[("AZAMI_E2E_THREAD", &session)],
        )
        .await
        .map(|member| member.with_identity("codex", session))
}
