//! Reusable engine algorithms. No game catalogs, material IDs or creature kinds.
pub mod cell_contacts;
pub mod region_cache;
pub mod terrain_mesh;

pub mod fs_events;

pub mod fields;
pub mod material;

pub mod drive;

pub mod liquid_contact;

pub mod air_wake;
pub mod chain;
pub mod chain_rest;
pub(crate) mod field_index;
pub mod flow_tiles;
pub mod flows;
pub mod gpu_flows;
pub mod joint_loads;
pub mod medium_drag;

pub mod cell_neighborhood;
pub mod cell_transport;
pub mod grid_traversal;

pub mod sweep_forecast;

pub mod field_tiles;
pub mod gpu_field_cache;
pub mod gpu_fields;

pub mod heightfield;
pub mod ranked_search;
pub mod restore_contacts;

pub mod cell_memo;

pub mod grid_connectivity;

pub mod contact_patch;

pub mod gpu_activity;

pub mod snapshot_ranges;

pub mod connected_support;
pub mod material_library;
pub mod surface_motion;
pub mod thermal;
pub mod thermal_contacts;
pub mod welds;

pub mod gpu_particles;

pub mod slot_pool;

pub mod gpu_particle_feedback;

pub mod gpu_cell_release;
pub mod kinematic_boxes;

pub mod one_way;

pub mod particle_motion;

pub mod flutter;

pub mod surface_float;

pub mod tractor;

pub mod impact;

pub mod refraction;

pub mod cave_columns;

pub mod profile_brush;

pub mod environment;

pub mod scalar_grid;

pub mod brush_noise;

pub mod gpu_relief;

pub mod block_partition;

pub mod grid_ring;

pub mod gpu_normal;

pub mod grain_texture;
