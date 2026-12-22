//! The profiles of traffic lights and barriers, in `def/world/semaphore_profile*.sii`:
//!
//! ```text
//! tr_semaphore_profile : tr_sem_prof.cr_1x1
//! {
//!     inherited: tr_sem_prof.other
//!     type[0]: traffic_light_major
//!     type[1]: barrier_manual
//! }
//! ```
//!
//! A map item names a profile by the token of `cr_1x1`. Entry `n` of the list is
//! for the semaphores of the prefab with id `n`, and the last entry for those past
//! the end (checked on the game's junctions: read by place in the table instead of
//! by id, a fifth of the lanes with a light would obey none).

use crate::sii::{key_value, strip_comment, unit_name};
use crate::token::string_to_token;

/// Most entries read of one list.
const MAX_ENTRIES: usize = 1024;

/// One profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemaphoreProfile {
    pub token: u64,
    /// The profile whose types count where this one gives none.
    pub inherited: Option<u64>,
    /// For each semaphore whether it is a traffic light; `None` where the list has a hole.
    pub lights: Vec<Option<bool>>,
}

impl SemaphoreProfile {
    /// Whether semaphore `id` is a traffic light; `None` when this profile does not say.
    pub fn is_light(&self, id: u32) -> Option<bool> {
        let own = self.lights.get(id as usize);
        *own.or(self.lights.last())?
    }
}

/// Reads every profile of a definition file; text that does not fit is skipped.
pub fn parse_semaphore_profiles(text: &str) -> Vec<SemaphoreProfile> {
    let mut profiles = Vec::new();
    let mut current: Option<SemaphoreProfile> = None;
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if let Some(name) = unit_name(line, "tr_semaphore_profile") {
            current = string_to_token(name).map(|token| SemaphoreProfile {
                token,
                inherited: None,
                lights: Vec::new(),
            });
            continue;
        }
        let Some(profile) = &mut current else {
            continue;
        };
        if line.starts_with('}') {
            profiles.extend(current.take());
            continue;
        }
        let Some((key, value)) = key_value(line) else {
            continue;
        };
        if key == "inherited" {
            profile.inherited = value.split_once('.').and_then(|(_, n)| string_to_token(n));
        } else if let Some(index) = key.strip_prefix("type[").and_then(|k| k.strip_suffix(']')) {
            let at = match index {
                "" => Some(profile.lights.len()),
                n => n.parse().ok(),
            };
            if let Some(at) = at.filter(|at| *at < MAX_ENTRIES) {
                if profile.lights.len() <= at {
                    profile.lights.resize(at + 1, None);
                }
                profile.lights[at] = Some(value.starts_with("traffic_light"));
            }
        }
    }
    profiles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_says_by_id_which_semaphores_are_lights() {
        let text = "SiiNunit\n{\ntr_semaphore_profile : tr_sem_prof.cross\n{\n\
            type[0]: traffic_light_major # the main road\n\
            type[2]: barrier_manual\n\
            type[99999999]: traffic_light\n}\n\
            tr_semaphore_profile : tr_sem_prof.cross_2\n{\n\
            inherited: tr_sem_prof.cross\n}\n\
            tr_semaphore_profile : tr_sem_prof.all\n{\n type[]: traffic_light\n}\n}\n";
        let [cross, heir, all] = &parse_semaphore_profiles(text)[..] else {
            panic!("three profiles")
        };
        assert_eq!(cross.token, string_to_token("cross").unwrap());
        assert_eq!(cross.lights, [Some(true), None, Some(false)]);
        assert_eq!(cross.is_light(0), Some(true));
        assert_eq!(cross.is_light(1), None, "a hole");
        assert_eq!(cross.is_light(7), Some(false), "the last counts on");
        assert_eq!(
            (heir.inherited, heir.is_light(0)),
            (Some(cross.token), None)
        );
        assert_eq!(all.is_light(5), Some(true));
    }

    #[test]
    fn text_that_does_not_fit_is_skipped() {
        assert!(parse_semaphore_profiles("type[0]: traffic_light\n}\n").is_empty());
        let cut = "tr_semaphore_profile : tr_sem_prof.cut\n{\ntype[0]: traffic_light";
        assert!(parse_semaphore_profiles(cut).is_empty());
    }
}
