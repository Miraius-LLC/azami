use std::fmt::Write as _;

use azami_i18n::{Catalog, CatalogError, Language, MessageValue};

use super::{Picker, PickerClient, Run};

/// The picker catalog for the language resolved by the caller.
pub struct PickerText(Catalog);

impl PickerText {
    pub fn new(language: Language) -> Result<Self, CatalogError> {
        let source = match language {
            Language::English => include_str!("en.ftl"),
            Language::Japanese => include_str!("ja.ftl"),
        };
        Catalog::new(language, source).map(Self)
    }

    pub fn render<C: PickerClient>(&self, picker: &Picker<'_, C>) -> Result<String, CatalogError> {
        let mut screen = match &picker.view.run {
            Run::New { formation } => {
                let formation = plain_text(formation);
                self.0
                    .render("new-run", &[("formation", MessageValue::Text(&formation))])?
            }
            Run::Active {
                formation,
                started_at,
                ..
            } => {
                let formation = plain_text(formation);
                let started_at = plain_text(started_at);
                self.0.render(
                    "active-run",
                    &[
                        ("formation", MessageValue::Text(&formation)),
                        ("time", MessageValue::Text(&started_at)),
                    ],
                )?
            }
        };
        let unassigned = self.0.render("unassigned", &[])?;
        for row in picker.rows() {
            let focus = if row.focused { '>' } else { ' ' };
            let label = plain_text(row.label);
            let role = row.role.map(plain_text);
            let _ = write!(
                screen,
                "\n{focus} {label}  {}",
                role.as_deref().unwrap_or(&unassigned)
            );
        }
        screen.push('\n');
        screen.push_str(&self.0.render("controls", &[])?);
        Ok(screen)
    }
}

fn plain_text(label: &str) -> String {
    label
        .chars()
        .filter(|character| !character.is_control())
        .collect()
}
