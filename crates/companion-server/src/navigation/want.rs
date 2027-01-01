//! Where a route should lead: a point a device chose, or the place of the job, and the stops
//! on the way.

use cabpilot_protocol::messages::{CoachStop, DestinationSource, JobPlaces, StopKind};
use map_route::Drive;
use telemetry_ipc::frame::job;

use super::State;
use super::mode::route_mode;
use crate::telemetry::{CITY_STOP, JobNames};

/// The longest name a device may give its destination, in characters.
const LABEL_CHARS: usize = 100;

/// A stop to make on the way.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Via {
    pub(super) id: u32,
    pub(super) point: [f32; 2],
    pub(super) label: Option<String>,
    pub(super) kind: Option<StopKind>,
}

/// The destination a route is for, the stops to make on the way, in order, what the route should be and what drives it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Want {
    pub(super) drive: Drive,
    pub(super) vias: Vec<Via>,
    pub(super) source: DestinationSource,
    pub(super) point: [f32; 2],
    pub(super) label: Option<String>,
}

impl Want {
    /// Where the truck is to go first: the next stop, else the destination.
    pub(super) fn next_point(&self) -> [f32; 2] {
        self.vias.first().map_or(self.point, |via| via.point)
    }
}

impl State {
    /// What a way is looked for now.
    pub(super) fn drive(&self) -> Drive {
        Drive {
            mode: route_mode(self.mode),
            vehicle: self.vehicle,
        }
    }

    /// The destination wanted now: a chosen point, else the job's, else the
    /// last of the stops; and the stops before it.
    pub(super) fn want(&self, job: Option<&JobPlaces>) -> Option<Want> {
        let drive = self.drive();
        let mut vias = self.vias.clone();
        if let Some(([x, z], label)) = &self.user {
            return Some(Want {
                drive,
                vias,
                source: DestinationSource::User,
                point: [*x as f32, *z as f32],
                label: label.clone(),
            });
        }
        if let Some((point, label)) = self.job_destination(job) {
            return Some(Want {
                drive,
                vias,
                source: DestinationSource::Job,
                point,
                label,
            });
        }
        let last = vias.pop()?;
        Some(Want {
            drive,
            vias,
            source: DestinationSource::User,
            point: last.point,
            label: last.label,
        })
    }

    pub(super) fn job_destination(
        &self,
        job: Option<&JobPlaces>,
    ) -> Option<([f32; 2], Option<String>)> {
        if let Some(coach) = job.and_then(|j| j.coach.as_ref()) {
            return self.coach_destination(coach.stops.get(coach.next as usize)?);
        }
        let places = job.filter(|j| j.has_destination())?;
        // A load still to be picked up is led to first.
        let to_source = places.cargo_loaded == Some(false)
            && (places.source_city.is_some() || places.source_company.is_some());
        let (city, company) = if to_source {
            (&places.source_city, &places.source_company)
        } else {
            (&places.destination_city, &places.destination_company)
        };
        let (city, company) = (city.as_deref(), company.as_deref());
        let token = |name: Option<&str>| name.map_or(0, job::token);
        let graph = self.router.as_ref()?.graph();
        let point = graph.find_place(token(city), token(company))?;
        Some((point, label_of(&self.names, city, company)))
    }

    /// Where a coach stops. The game names a stop by its city, or a tourist stop
    /// by its viewpoint.
    fn coach_destination(&self, stop: &CoachStop) -> Option<([f32; 2], Option<String>)> {
        let id = stop.id.as_deref()?.rsplit('.').next()?;
        let viewpoint = stop.kind.as_deref() != Some(CITY_STOP);
        let graph = self.router.as_ref()?.graph();
        let point = graph.find_coach_stop(viewpoint, job::token(id))?;
        let label = clean_label(stop.name.as_deref()).unwrap_or_else(|| pretty(id));
        Some((point, Some(label)))
    }
}

/// Without a name from the game, the id made readable: `ger_cargo` is not a
/// name, but it is better than nothing.
fn pretty(id: &str) -> String {
    let mut out = String::new();
    for (i, word) in id.split('_').filter(|w| !w.is_empty()).enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

fn label_of(names: &JobNames, city: Option<&str>, company: Option<&str>) -> Option<String> {
    let company = company.map(|id| names.company(id).map_or_else(|| pretty(id), str::to_owned));
    let city = city.map(|id| names.city(id).map_or_else(|| pretty(id), str::to_owned));
    match (company, city) {
        (Some(c), Some(t)) => Some(format!("{c}, {t}")),
        (company, city) => company.or(city),
    }
}

pub(super) fn is_position(x: f64, z: f64) -> bool {
    x.is_finite() && z.is_finite() && x.abs() < 1e7 && z.abs() < 1e7
}

/// Every device shows the label: keep it short and printable.
pub(super) fn clean_label(label: Option<&str>) -> Option<String> {
    let label: String = label?
        .chars()
        .filter(|c| !c.is_control())
        .take(LABEL_CHARS)
        .collect();
    let label = label.trim();
    (!label.is_empty()).then(|| label.to_owned())
}
