use crate::{Member, Result, World};

pub async fn start(world: &World, name: &str) -> Result<Member> {
    let session = uuid::Uuid::new_v4().to_string();
    world
        .member(
            name,
            &world.root().join("bin/claude"),
            &["claude-peer"],
            &[("CLAUDE_CODE_SESSION_ID", &session)],
        )
        .await
        .map(|member| member.with_identity("claude-code", session))
}
