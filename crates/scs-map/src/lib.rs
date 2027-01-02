//! Reads ETS2/ATS map sectors: the items (roads, prefabs, cities, ...) and the
//! nodes they hang on, and turns a road into a curve.
//!
//! Sector files are untrusted input (a mod can ship anything): every read is
//! bounds-checked, every count is checked against the file's length before it
//! drives a loop, and a sector whose items do not add up exactly to its length
//! is rejected rather than half-trusted.

mod city_def;
mod company_def;
mod country_def;
mod country_names;
mod error;
mod external_map;
mod ferry_def;
mod geometry;
mod l10n;
mod map_file;
mod model_def;
mod prefab;
mod prefab_def;
mod reader;
mod road_look;
mod roundabout;
mod sector;
mod semaphore_def;
mod sii;
mod speed_limits;
mod surface;
mod terrain_def;
mod token;

pub use city_def::{CityDef, parse_city_defs};
pub use company_def::{CompanyDef, parse_company_defs};
pub use country_def::{CountryDef, parse_country_defs};
pub use country_names::name_by_iso_code;
pub use error::MapError;
pub use external_map::parse_external_maps;
pub use ferry_def::{FerryConnection, FerryName, parse_ferry_connection, parse_ferry_name};
pub use geometry::{SECTOR_SIZE, road_curve, road_curve_heights, sector_name, sector_of};
pub use l10n::{AlbumObject, parse_localization, parse_photo_album};
pub use map_file::parse_map_scale;
pub use model_def::{
    ModelBounds, ModelDef, has_speed_camera, parse_camera_model_defs, parse_model_defs,
    parse_sign_defs,
};
pub use prefab::{
    LANE_TYPE_AREA, MapPoint, NavCurve, NodeLanes, Placement, PrefabDescriptor, PrefabNode,
    SPAWN_BUS_STATION, SPAWN_BUY_GARAGE, SPAWN_COMPANY, SPAWN_GAS, SPAWN_RECRUITMENT,
    SPAWN_SERVICE, SPAWN_TRUCK_DEALER, SPAWN_WEIGH_STATION, Semaphore, SpawnPoint, TriggerPoint,
};
pub use prefab_def::{PrefabDef, descriptor_is_roundabout, parse_prefab_defs};
pub use road_look::{RoadLook, parse_road_looks};
pub use sector::{
    BusStopItem, CLOSED_TO_BUSES, CLOSED_TO_CARS, CLOSED_TO_TRUCKS, CityItem, CompanyItem,
    CutsceneItem, Detail, FerryItem, Item, ItemKind, MapAreaItem, ModelItem, Node,
    OLDEST_SUPPORTED_VERSION, OVERLAY_LANDMARK, OVERLAY_PARKING, OVERLAY_ROAD, OverlayItem,
    PrefabItem, RoadItem, SUPPORTED_VERSION, Sector, ServiceItem, SignItem, TriggerItem,
};
pub use semaphore_def::{SemaphoreProfile, parse_semaphore_profiles};
pub use speed_limits::{ClassLimit, parse_speed_limits, parse_traffic_lane_classes};
pub use surface::{Quads, Slope, StripSide, Surface, SurfaceDefs, SurfaceGrid};
pub use terrain_def::{
    TerrainProfile, is_water_material, parse_terrain_materials, parse_terrain_profiles,
};
pub use token::{MAX_LEN as TOKEN_MAX_LEN, string_to_token, token_to_string};
