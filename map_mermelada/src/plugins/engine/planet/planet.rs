use bevy::{
    asset::RenderAssetUsages, ecs::{event::Trigger, relationship::RelationshipSourceCollection}, math::{U16Vec2, U64Vec2,ops::sqrt}, mesh::{Indices, PrimitiveTopology, primitives}, pbr::wireframe::{Wireframe, WireframeColor, WireframePlugin}, prelude::*,
};

use crate::plugins::camera::camera_control::Camera;

pub fn planet_api_plugin(app: &mut App) {
    app.add_plugins(WireframePlugin::default())
        .add_observer(on_add_tile)
        .add_observer(change_tile)
        .add_systems(Startup,add_cube);
}



fn add_cube(mut commands: Commands) {
    let faces = [
        CubeFace::Front,
        CubeFace::Back,
        CubeFace::Left,
        CubeFace::Right,
        CubeFace::Up,
        CubeFace::Down,
    ];

    commands.spawn_batch(
        faces
            .into_iter()
            .map(|face| Tile::new(face, U64Vec2::new(0, 0), 1,8,5.0)),
    );
}



fn on_add_tile(
    triger: On<Add<Tile>>,
    qtile:Query<&Tile>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let entity_tile = triger.entity;
    if let Ok(tile) = qtile.get(entity_tile){
        commands
            .entity(entity_tile)
            .insert(Mesh3d(meshes.add(generate_grid(&tile))));
        commands
            .entity(entity_tile)
            .insert(MeshMaterial3d(materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.0, 0.0, 1.0), // Transparente para ver solo las líneas
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                ..default()
            })));
        commands.entity(entity_tile).insert(Wireframe);
        commands.entity(entity_tile).insert(WireframeColor {
            color: Color::srgb(0.0, 1.0, 0.4), // Color verde brillante para las líneas
        });
        commands
            .entity(entity_tile)
            .insert(Transform::from_xyz(0.0, 0.0, 0.0));
    }
}


/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|PLANETA|--------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

#[derive(EntityEvent)]
#[entity_event(propagate,auto_propagate)]
struct TileSubdivide{
    pub entity:Entity,
    pub lod:bool,
}


#[derive(Component)]
struct Planet{
    radio:f64,
}


fn change_tile(eplanet:On<TileSubdivide>,qtile:Query<&Tile>){
    let planet = eplanet.observer();
    let tile= eplanet.original_event_target();
    let lod:bool = eplanet.event().lod;
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|--------------------------------------------------------|DATOS|---------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

#[derive(PartialEq,Clone)]
enum CubeFace {
    Up,
    Down,
    Front,
    Back,
    Left,
    Right,
}

#[derive(Component,Clone)]
struct Tile {
    orientation: CubeFace,
    position: U64Vec2,
    zoom_level: u8,
    resolution: u8,
    radio:f64,
}

impl Tile {
    fn new(orientation: CubeFace, position: U64Vec2, zoom_level: u8, resolution: u8,radio:f64) -> Self {
        Self {
            orientation,
            position,
            zoom_level,
            resolution,
            radio,
        }
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-----------------------------------------------------|GENERADORES|------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

fn generate_grid(tile: &Tile) -> Mesh {
    let mut p_vertex: Vec<Vec3> = Vec::new();
    let div:f32 = (1_u32 << tile.zoom_level as u32) as f32;

    for pv in 0..tile.resolution {
        for pu in 0..tile.resolution {
            let v = pv as f32/div;
            let u = pu as f32/div;
            let ver = get_vertex_position(u, v, &tile);
            p_vertex.push(spherize(ver));
        }
    }
    let index: Indices = Indices::U16(get_index(tile));
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, p_vertex)
    .with_inserted_indices(index)
}

fn get_index(tile: &Tile) -> Vec<u16> {
    let mut p_index: Vec<u16> = Vec::new();

    for x in 0..(tile.resolution - 1) as u16 {
        for y in 0..(tile.resolution - 1) as u16 {
            let vertices_por_fila: u16 = tile.resolution as u16;

            let top_left: u16 = y * &vertices_por_fila + x; //A
            let top_right: u16 = &top_left + 1; //B
            let bottom_left: u16 = (y + 1) * &vertices_por_fila + x; //C
            let bottom_right: u16 = &bottom_left + 1; //D
            p_index.push(top_right);
            p_index.push(bottom_left);
            p_index.push(top_left);
            p_index.push(bottom_left);
            p_index.push(top_right);
            p_index.push(bottom_right);
        }
    }
    p_index
}

fn get_vertex_position(u: f32, v: f32, tile: &Tile) -> Vec3 {
    let d_u: f32 = (u / (tile.resolution - 1) as f32).remap(0.0, 1.0, -1.0, 1.0);
    let d_v: f32 = (v / (tile.resolution - 1) as f32).remap(0.0, 1.0, -1.0, 1.0);

    match tile.orientation {
        CubeFace::Up => Vec3::new(d_v, 1.0, d_u),    //Check
        CubeFace::Down => Vec3::new(d_u, -1.0, d_v),  // Check
        CubeFace::Front => Vec3::new(d_u, d_v, 1.0), // Check
        CubeFace::Back => Vec3::new(d_v, d_u, -1.0),  //Check
        CubeFace::Left => Vec3::new(1.0, d_u, d_v),  //Check
        CubeFace::Right => Vec3::new(-1.0, d_v, d_u), //Check
    }
}

fn spherize(v:Vec3) -> Vec3{
    let x = spherize_calk(v.x,v.y,v.z);
    let y = spherize_calk(v.y,v.x,v.z);
    let z = spherize_calk(v.z,v.x,v.y);
    Vec3::new(x, y, z)

}

fn spherize_calk(a:f32,b:f32,c:f32) -> f32{
    let qb:f32 = b*b;
    let qc:f32 = c*c;
    a*sqrt(1.0-(qb/2.0)-(qc/2.0)+((qb*qc)/3.0))
}


/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|EVENTOS|--------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

