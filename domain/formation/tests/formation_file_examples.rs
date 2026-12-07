use azami_formation::FormationDefinition;

const GUIDE: &str = include_str!("../../../docs/formation-file.md");

#[test]
fn reads_formation_examples_from_the_guide() {
    let guide = GUIDE.replace("\r\n", "\n");
    let mut examples = guide.split("```toml\n").skip(1).peekable();
    assert!(
        examples.peek().is_some(),
        "the Formation guide must contain a TOML example"
    );

    for (index, block) in examples.enumerate() {
        let (example, _) = block.split_once("\n```").expect("close the TOML example");
        FormationDefinition::from_toml(example)
            .unwrap_or_else(|error| panic!("Formation guide example {}: {error}", index + 1));
    }
}
