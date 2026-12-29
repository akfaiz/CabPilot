//! Finding a city, a company's depot, a truck dealer or a landmark by name.

use std::collections::BTreeSet;

use crate::graph::{GraphBuilder, PoiKind, RouteGraph};

/// What a search found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoundKind {
    City,
    Company,
    Dealer,
    Landmark,
}

/// Words that ask for every place of a kind, as typed in the apps' languages and folded.
const DEALER_WORDS: &[&str] = &[
    "dealer",
    "handler",
    "lkw-handler",
    "concessionaria",
    "truck",
    "truk",
];
const LANDMARK_WORDS: &[&str] = &[
    "landmark",
    "markah",
    "tanah",
    "sehenswurdigkeit",
    "ponto",
    "turistico",
];

/// A place whose name matched a search.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found<'a> {
    pub kind: FoundKind,
    /// The company's name, the city's for a city, a dealer's brand or a landmark's name.
    pub name: &'a str,
    /// The city a company's depot is in, or the one nearest to a dealer or landmark; `None` for a city itself.
    pub city: Option<&'a str>,
    /// Where to lead to. For a city this is its depot nearest to the center,
    /// because the center itself is often far from any road.
    pub position: [f32; 2],
    /// Straight-line meters from the point asked from.
    pub distance_m: Option<f32>,
    /// How well it matched: 0 a city whose name starts with the query, 1 anything else whose name does, 2 any other.
    pub rank: u8,
}

/// `text` in lower case without the accents of Latin letters, so that
/// "dusseldorf" finds "Düsseldorf" and "lodz" finds "Łódź".
fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => out.push('a'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'ď' | 'đ' => out.push('d'),
            'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => out.push('e'),
            'ğ' => out.push('g'),
            'í' | 'ì' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => out.push('i'),
            'ĺ' | 'ľ' | 'ł' => out.push('l'),
            'ñ' | 'ń' | 'ň' => out.push('n'),
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ō' | 'ő' => out.push('o'),
            'ŕ' | 'ř' => out.push('r'),
            'ś' | 'ş' | 'š' | 'ș' => out.push('s'),
            'ţ' | 'ť' | 'ț' => out.push('t'),
            'ú' | 'ù' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'ź' | 'ż' | 'ž' => out.push('z'),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            // Accents written as marks of their own.
            '\u{300}'..='\u{36f}' => {}
            c => out.push(c),
        }
    }
    out
}

/// Where a point is, as far as the map can say: the nearest city and the country it is in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Located<'a> {
    pub city: &'a str,
    /// `None` for a graph written before countries were kept.
    pub country: Option<&'a str>,
    /// Straight-line meters from the point to the city's nearest center item.
    pub distance_m: f32,
}

/// The places of a graph and their names without its roads, for a program that only searches: a small part of the
/// graph's memory.
#[derive(Clone, Debug)]
pub struct PlaceIndex(RouteGraph);

impl PlaceIndex {
    /// `None` when the graph does not know what places are called (see [`RouteGraph::has_names`]).
    pub fn new(graph: RouteGraph) -> Option<Self> {
        graph.has_names().then(|| {
            let mut index = GraphBuilder::new().finish("");
            index.places = graph.places;
            index.pois = graph.pois;
            index.city_names = graph.city_names;
            index.city_countries = graph.city_countries;
            index.company_names = graph.company_names;
            Self(index)
        })
    }

    /// As [`RouteGraph::search`].
    pub fn search(&self, query: &str, from: Option<[f32; 2]>, limit: usize) -> Vec<Found<'_>> {
        self.0.search(query, from, limit)
    }
}

impl RouteGraph {
    /// The city nearest to `point` by its center items, with its country. `None` when the graph has no city names.
    pub fn locate(&self, point: [f32; 2]) -> Option<Located<'_>> {
        self.places
            .iter()
            .filter(|p| p.company == 0 && self.city_names.contains_key(&p.city))
            .map(|p| {
                (
                    p,
                    (p.position[0] - point[0]).hypot(p.position[1] - point[1]),
                )
            })
            .filter(|(_, away)| away.is_finite())
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(place, distance_m)| Located {
                city: self.city_names[&place.city].as_str(),
                country: self.city_countries.get(&place.city).map(String::as_str),
                distance_m,
            })
    }

    /// Whether the graph knows what places are called; a graph file written
    /// before names were kept cannot be searched.
    pub fn has_names(&self) -> bool {
        !self.city_names.is_empty() || !self.company_names.is_empty()
    }

    /// The cities, depots, dealers and landmarks whose name and city together hold
    /// every word of `query`; a word that names a kind ("dealer", "landmark")
    /// matches all of that kind. Cities whose name starts with the query come
    /// first, then whatever else has a name that does, then the rest, each
    /// nearest to `from` first. At most `limit`.
    pub fn search(&self, query: &str, from: Option<[f32; 2]>, limit: usize) -> Vec<Found<'_>> {
        let query = fold(query.trim());
        let words: Vec<&str> = query.split_whitespace().collect();
        if words.is_empty() {
            return Vec::new();
        }
        let distance = |p: [f32; 2]| from.map(|f| (p[0] - f[0]).hypot(p[1] - f[1]));
        // The map places several center items for one large city.
        let mut cities = BTreeSet::new();
        let mut found: Vec<Found<'_>> = self
            .places
            .iter()
            .filter(|place| place.company != 0 || cities.insert(place.city))
            .filter_map(|place| {
                let city = self.city_names.get(&place.city).map(String::as_str);
                let (name, city, rank) = if place.company == 0 {
                    (city?, None, 0)
                } else {
                    (self.company_names.get(&place.company)?.as_str(), city, 1)
                };
                let text = fold(&format!("{name} {}", city.unwrap_or("")));
                words.iter().all(|w| text.contains(w)).then(|| {
                    let rank = if text.starts_with(&query) { rank } else { 2 };
                    let position = if place.company == 0 {
                        self.way_into(place.city, place.position)
                    } else {
                        place.position
                    };
                    Found {
                        kind: if place.company == 0 {
                            FoundKind::City
                        } else {
                            FoundKind::Company
                        },
                        name,
                        city,
                        position,
                        distance_m: distance(position),
                        rank,
                    }
                })
            })
            .collect();
        found.extend(self.pois().iter().filter_map(|poi| {
            let city = self.locate(poi.position).map(|near| near.city);
            let text = fold(&format!("{} {}", poi.name, city.unwrap_or("")));
            let (kind, kind_words) = match poi.kind {
                PoiKind::Dealer => (FoundKind::Dealer, DEALER_WORDS),
                PoiKind::Landmark => (FoundKind::Landmark, LANDMARK_WORDS),
            };
            (words.iter())
                .all(|w| text.contains(w) || kind_words.contains(w))
                .then(|| Found {
                    kind,
                    name: &poi.name,
                    city,
                    position: poi.position,
                    distance_m: distance(poi.position),
                    rank: if text.starts_with(&query) { 1 } else { 2 },
                })
        }));
        found.sort_by(|a, b| {
            let far = |f: &Found<'_>| f.distance_m.unwrap_or(0.0);
            a.rank
                .cmp(&b.rank)
                .then_with(|| far(a).total_cmp(&far(b)))
                .then_with(|| (a.name, a.city).cmp(&(b.name, b.city)))
        });
        found.truncate(limit);
        found
    }

    /// The depot of `city` nearest to the middle of its center items, else
    /// `or`, one of those items.
    fn way_into(&self, city: u64, or: [f32; 2]) -> [f32; 2] {
        let of_city = || self.places.iter().filter(move |p| p.city == city);
        let (mut sum, mut count) = ([0.0_f32; 2], 0.0_f32);
        for p in of_city().filter(|p| p.company == 0) {
            sum = [sum[0] + p.position[0], sum[1] + p.position[1]];
            count += 1.0;
        }
        let middle = [sum[0] / count.max(1.0), sum[1] / count.max(1.0)];
        let off = |p: [f32; 2]| (p[0] - middle[0]).hypot(p[1] - middle[1]);
        of_city()
            .filter(|p| p.company != 0)
            .map(|p| p.position)
            .min_by(|a, b| off(*a).total_cmp(&off(*b)))
            .unwrap_or(or)
    }
}
