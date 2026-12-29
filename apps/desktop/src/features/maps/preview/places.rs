//! Finding a place on the previewed map by name: the tablet's own search, over
//! the route data that is kept beside each package. Reading that file and
//! searching happen off the UI thread.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use gpui_kit::component::list::{ListDelegate, ListItem, ListState};
use gpui_kit::component::{ActiveTheme as _, IndexPath, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, SharedString, Task, Window, div};
use map_route::{FoundKind, PlaceIndex, RouteGraph};

use crate::i18n::{self, Language, tr};

/// The most places offered, as many as the tablet gets.
const MAX_FOUND: usize = 30;
/// What the route data's file is called: the package's name and this.
const ROUTES_SUFFIX: &str = ".cabroute";

/// A place that was found.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundPlace {
    kind: FoundKind,
    name: SharedString,
    city: Option<SharedString>,
    /// Game meters: x east, z south.
    position: [f32; 2],
}

impl FoundPlace {
    #[must_use]
    pub fn name(&self) -> SharedString {
        self.name.clone()
    }

    #[must_use]
    pub fn position(&self) -> [f32; 2] {
        self.position
    }

    /// What it is, and in which city.
    #[must_use]
    pub fn detail(&self, t: Language) -> SharedString {
        let kind = match self.kind {
            FoundKind::City => tr!(t, "place_city"),
            FoundKind::Company => tr!(t, "place_company"),
            FoundKind::Dealer => tr!(t, "place_dealer"),
            FoundKind::Landmark => tr!(t, "place_landmark"),
        };
        match &self.city {
            Some(city) => format!("{kind} · {city}").into(),
            None => kind,
        }
    }
}

/// The places of one map. The file is read when it is first needed.
#[derive(Debug)]
pub struct Places {
    file: PathBuf,
    /// `None` inside: there is no such file, or it does not name places.
    index: OnceLock<Option<PlaceIndex>>,
}

impl Places {
    /// The places of the map whose package is at `package`.
    pub fn beside(package: &Path) -> Self {
        let mut file = package.as_os_str().to_owned();
        file.push(ROUTES_SUFFIX);
        Self {
            file: file.into(),
            index: OnceLock::new(),
        }
    }

    /// Reads the file unless that was done, and waits for another thread that is at it. Not for the UI thread.
    pub fn index(&self) -> Option<&PlaceIndex> {
        self.index
            .get_or_init(|| {
                let bytes = std::fs::read(&self.file).ok()?;
                PlaceIndex::new(RouteGraph::from_bytes(&bytes).ok()?)
            })
            .as_ref()
    }

    fn is_read(&self) -> bool {
        self.index.get().is_some()
    }

    /// What matches `query`, best first. Not for the UI thread.
    pub fn find(&self, query: &str) -> Answer {
        let Some(index) = self.index() else {
            return Answer::Unsearchable;
        };
        let found = index.search(query, None, MAX_FOUND);
        if found.is_empty() {
            return Answer::Nothing;
        }
        Answer::Found(
            found
                .into_iter()
                .map(|place| FoundPlace {
                    kind: place.kind,
                    name: place.name.to_owned().into(),
                    city: place.city.map(|city| city.to_owned().into()),
                    position: place.position,
                })
                .collect(),
        )
    }
}

/// The outcome of a search.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Found(Vec<FoundPlace>),
    Nothing,
    /// This map has no names to search.
    Unsearchable,
}

/// The list under the search field.
pub struct PlaceList {
    places: Arc<Places>,
    /// What the answer is to; empty before the first search.
    query: String,
    answer: Answer,
    searching: bool,
}

impl PlaceList {
    pub fn new(places: Arc<Places>) -> Self {
        Self {
            places,
            query: String::new(),
            answer: Answer::Nothing,
            searching: false,
        }
    }

    pub fn answered(&mut self, query: String, answer: Answer) {
        self.query = query;
        self.answer = answer;
        self.searching = false;
    }

    /// The answer to `query`, if that is what was searched for last.
    pub fn answer_to(&self, query: &str) -> Option<&Answer> {
        (!query.is_empty() && self.query == query).then_some(&self.answer)
    }

    pub fn place(&self, row: usize) -> Option<&FoundPlace> {
        match &self.answer {
            Answer::Found(places) => places.get(row),
            _ => None,
        }
    }
}

impl ListDelegate for PlaceList {
    type Item = ListItem;

    fn perform_search(
        &mut self,
        query: &str,
        window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Task<()> {
        let query = query.trim().to_owned();
        if query.is_empty() {
            self.answered(query, Answer::Nothing);
            return Task::ready(());
        }
        self.searching = true;
        let places = self.places.clone();
        cx.spawn_in(window, async move |list, cx| {
            let (query, answer) = cx
                .background_spawn(async move {
                    let answer = places.find(&query);
                    (query, answer)
                })
                .await;
            let _ = list.update(cx, |list, cx| {
                list.delegate_mut().answered(query, answer);
                cx.notify();
            });
        })
    }

    fn items_count(&self, _: usize, _: &App) -> usize {
        match &self.answer {
            Answer::Found(places) => places.len(),
            _ => 0,
        }
    }

    fn item_accessibility_label(&self, ix: IndexPath, cx: &App) -> Option<SharedString> {
        let place = self.place(ix.row)?;
        let detail = place.detail(i18n::current(cx));
        Some(format!("{}, {detail}", place.name).into())
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let place = self.place(ix.row)?;
        Some(
            ListItem::new(ix.row).child(
                v_flex()
                    .min_w_0()
                    .child(div().truncate().child(place.name.clone()))
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(place.detail(i18n::current(cx))),
                    ),
            ),
        )
    }

    /// Only while the file is read: later searches are too quick for a sign of waiting.
    fn loading(&self, _: &App) -> bool {
        self.searching && !self.places.is_read()
    }

    fn set_selected_index(
        &mut self,
        _: Option<IndexPath>,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) {
    }
}
