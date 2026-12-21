//! Company definitions: the name a company is shown with.
//!
//! The definitions are text in `def/company/*.sui` (and `def/company*.sii` for
//! mods):
//!
//! ```text
//! company_permanent: company.permanent.stokes
//! {
//!     name: "Stokes"
//!     sort_name: "stokes"
//! }
//! ```
//!
//! A company item on the map names its company by the token of the part after
//! `company.permanent.`.

use crate::sii::{key_value, quoted, strip_comment, unit_name};
use crate::token::string_to_token;

/// One company definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanyDef {
    /// The token company items refer to.
    pub token: u64,
    /// The display name (`name`).
    pub name: String,
}

/// Reads every `company_permanent` block of a definition file. A block with no
/// `name`, an empty one, or a unit name that is no token is skipped.
pub fn parse_company_defs(text: &str) -> Vec<CompanyDef> {
    let mut companies = Vec::new();
    // Token and name so far of the open block.
    let mut current: Option<(u64, Option<String>)> = None;
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(unit) = unit_name(line, "company_permanent") {
            current = unit
                .strip_prefix("permanent.")
                .and_then(string_to_token)
                .map(|token| (token, None));
            continue;
        }
        if let Some((key, value)) = key_value(line)
            && let Some((_, name)) = current.as_mut()
            && key == "name"
        {
            *name = quoted(&format!(":{value}")).map(str::to_owned);
        }
        if line.contains('}')
            && let Some((token, name)) = current.take()
            && let Some(name) = name.filter(|n| !n.trim().is_empty())
        {
            companies.push(CompanyDef { token, name });
        }
    }
    companies
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn companies_are_read_and_broken_blocks_are_skipped() {
        let text = "company_permanent: company.permanent.stokes\n{\n\tname: \"Stokes\"\n\tsort_name: \"stokes\"\n}\n\
                    company_permanent: company.permanent.blank\n{\n\tname: \"\"\n}\n\
                    company_permanent: company.other.thing\n{\n\tname: \"Never\"\n}\n";
        assert_eq!(
            parse_company_defs(text),
            vec![CompanyDef {
                token: string_to_token("stokes").unwrap(),
                name: "Stokes".into(),
            }]
        );
    }
}
