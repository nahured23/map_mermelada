//! Tests headless (sin ventana ni GPU): `cargo test`.
//! Simulan una cámara acercándose y verifican que los tiles se agreguen/quiten bien.

use super::{
    face::face_plugin,
    height_provider::height_provider_plugin,
    lod::lod_plugin,
    planet::planet_plugin,
    prelude::*,
    tile::tile_plugin,
    tile_provider::{TilePending, TileRetiring, tile_provider_plugin},
};
use bevy::prelude::*;

fn make_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), TransformPlugin));
    app.init_asset::<Mesh>().init_asset::<StandardMaterial>();
    app.add_plugins((
        planet_plugin,
        face_plugin,
        tile_plugin,
        tile_provider_plugin,
        height_provider_plugin,
        lod_plugin,
    ));
    app
}

fn check(app: &mut App, label: &str) -> (usize, u8) {
    let world = app.world_mut();
    let mut q = world.query_filtered::<(&Tile, &ChildOf, Option<&Mesh3d>), Without<TileRetiring>>();
    let mut per_face: std::collections::HashMap<Entity, Vec<Tile>> = Default::default();
    let mut n = 0;
    let mut maxz = 0;
    for (t, c, m) in q.iter(world) {
        assert!(m.is_some(), "tile without mesh");
        per_face.entry(c.parent()).or_default().push(t.clone());
        n += 1;
        maxz = maxz.max(t.zoom_level);
    }
    assert_eq!(per_face.len(), 6);
    for (_, tiles) in &per_face {
        let area: f64 = tiles
            .iter()
            .map(|t| 0.25f64.powi(t.zoom_level as i32))
            .sum();
        assert!((area - 1.0).abs() < 1e-9, "area {area}");
        // no overlap: no tile contains another
        for a in tiles {
            for b in tiles {
                if a.zoom_level < b.zoom_level {
                    let d = b.zoom_level - a.zoom_level;
                    assert!(
                        !((b.position.x >> d) == a.position.x
                            && (b.position.y >> d) == a.position.y),
                        "overlap"
                    );
                }
            }
        }
    }
    let mut sq = world.query::<&PlanetStats>();
    let s = *sq.single(world).unwrap();
    let front = per_face
        .values()
        .map(|v| v.iter().map(|t| t.zoom_level).max().unwrap())
        .collect::<Vec<_>>();
    let meshes = world.resource::<Assets<Mesh>>().len();
    println!(
        "{label:>22}: tiles={n} max_zoom={maxz} stats=({},{}) per-face-max={front:?} mesh_assets={meshes}",
        s.tiles, s.max_zoom
    );
    (n, maxz)
}

#[test]
fn zoom_adds_and_removes_tiles() {
    let mut app = make_app();
    app.world_mut().spawn(Planet::new(50.0));
    for _ in 0..3 {
        app.update();
    }
    let (n, z) = check(&mut app, "sin camara");
    assert_eq!((n, z), (24, 1));

    let cam = app
        .world_mut()
        .spawn((Camera3d::default(), Transform::from_xyz(0.0, 0.0, 150.0)))
        .id();
    let mut last = 0;
    for alt in [100.0, 20.0, 5.0, 1.0, 0.5, 0.05] {
        app.world_mut()
            .entity_mut(cam)
            .insert(Transform::from_xyz(0.0, 0.0, 50.0 + alt));
        for _ in 0..3 {
            app.update();
        }
        let (_, z) = check(&mut app, &format!("altura {alt}"));
        assert!(z >= last);
        last = z;
    }
    // cerca de una arista: Front y Left deben subdividirse los dos
    app.world_mut()
        .entity_mut(cam)
        .insert(Transform::from_translation(
            Vec3::new(1.0, 0.3, 1.0).normalize() * 50.6,
        ));
    for _ in 0..3 {
        app.update();
    }
    check(&mut app, "arista Front/Left");
    // alejarse: vuelve a pocos tiles
    app.world_mut()
        .entity_mut(cam)
        .insert(Transform::from_xyz(0.0, 0.0, 500.0));
    for _ in 0..3 {
        app.update();
    }
    let (n, _) = check(&mut app, "lejos");
    assert!(n < 60);
    // planeta movido y rotado
    let mut q = app.world_mut().query_filtered::<Entity, With<Planet>>();
    let p = q.single(app.world()).unwrap();
    app.world_mut()
        .entity_mut(p)
        .insert(Transform::from_xyz(1000.0, 0.0, 0.0).with_rotation(Quat::from_rotation_y(1.0)));
    app.world_mut()
        .entity_mut(cam)
        .insert(Transform::from_xyz(1000.0, 50.3, 0.0));
    for _ in 0..4 {
        app.update();
    }
    check(&mut app, "planeta movido (Up)");
    // despawn del planeta borra todo
    app.world_mut().entity_mut(p).despawn();
    app.update();
    let mut q = app.world_mut().query::<&Tile>();
    assert_eq!(q.iter(app.world()).count(), 0);
    println!("despawn OK");
}

#[test]
fn viewer_autospawns_camera_light_hud() {
    let mut app = make_app();
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins(super::viewer::viewer_plugin);
    app.world_mut().spawn(Planet::new(50.0));
    for _ in 0..4 {
        app.update();
    }
    let world = app.world_mut();
    let mut q = world.query::<(&PlanetCamera, &Transform)>();
    let (cam, t) = q.single(world).unwrap();
    println!(
        "camara: altitude={:?} pos={} dist={}",
        cam.altitude,
        t.translation,
        t.translation.length()
    );
    let mut l = world.query::<&DirectionalLight>();
    assert_eq!(l.iter(world).count(), 1);
    let mut h = world.query::<&Text>();
    println!("HUD:\n{}", h.single(world).unwrap().0);
    // zoom con la rueda: 30 "líneas"
    for _ in 0..30 {
        app.world_mut()
            .write_message(bevy::input::mouse::MouseWheel {
                unit: bevy::input::mouse::MouseScrollUnit::Line,
                x: 0.0,
                y: 1.0,
                window: Entity::PLACEHOLDER,
                phase: bevy::input::touch::TouchPhase::Moved,
            });
        app.update();
    }
    for _ in 0..3 {
        app.update();
    }
    let world = app.world_mut();
    let mut q = world.query::<&PlanetCamera>();
    println!(
        "tras zoom: altitude={:?}",
        q.single(world).unwrap().altitude
    );
    let mut h = world.query::<&Text>();
    println!("HUD:\n{}", h.single(world).unwrap().0);
}

// ------------------------------------------------------------------------------------------
// TileProvider
// ------------------------------------------------------------------------------------------

#[derive(Resource, Default)]
struct Requests(Vec<TileRequest>);

fn recording_provider(
    In(req): In<TileRequest>,
    mut log: ResMut<Requests>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) -> Handle<StandardMaterial> {
    log.0.push(req);
    // codificamos (zoom, x) en el color para verificar después
    materials.add(Color::srgb(
        req.zoom as f32 / 100.0,
        req.x as f32 / 10000.0,
        0.0,
    ))
}

fn count<F: bevy::ecs::query::QueryFilter>(app: &mut App) -> usize {
    let world = app.world_mut();
    let mut q = world.query_filtered::<(), F>();
    q.iter(world).count()
}

#[test]
fn provider_receives_requests_and_sets_material() {
    let mut app = make_app();
    app.init_resource::<Requests>();
    app.world_mut()
        .spawn((Planet::new(50.0), TileProvider::new(recording_provider)));
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(app.world().resource::<Requests>().0.len(), 24);

    app.world_mut()
        .spawn((Camera3d::default(), Transform::from_xyz(0.0, 0.0, 51.0)));
    for _ in 0..3 {
        app.update();
    }
    check(&mut app, "provider zoom");
    assert_eq!(count::<With<TilePending>>(&mut app), 0);
    assert_eq!(count::<With<TileRetiring>>(&mut app), 0);

    // cada tile tiene SU material (el que devolvió la función para sus parámetros)
    let world = app.world_mut();
    let mut q = world.query::<(&Tile, &MeshMaterial3d<StandardMaterial>, &Visibility)>();
    let mats = world.resource::<Assets<StandardMaterial>>();
    let mut n = 0;
    for (tile, mat, vis) in q.iter(world) {
        assert_eq!(*vis, Visibility::Inherited);
        let c = mats.get(&mat.0).unwrap().base_color.to_srgba();
        assert!((c.red * 100.0 - tile.zoom_level as f32).abs() < 0.01);
        assert!((c.green * 10000.0 - tile.position.x as f32).abs() < 0.6);
        n += 1;
    }
    let reqs = &world.resource::<Requests>().0;
    println!(
        "tiles={n} peticiones totales={} ejemplo={:?}",
        reqs.len(),
        reqs.last().unwrap()
    );
    let r = reqs.last().unwrap();
    assert!(r.x < r.tiles_per_side() && r.y < r.tiles_per_side());
    assert!((r.sphere_dir(Vec2::splat(0.5)).length() - 1.0).abs() < 1e-4);
}

#[derive(Resource, Default)]
struct HoldAll(bool);

fn holding_provider(
    In(req): In<TileRequest>,
    hold: Res<HoldAll>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) -> Handle<StandardMaterial> {
    if hold.0 {
        commands.entity(req.tile).insert(TileHold);
    }
    materials.add(Color::WHITE)
}

#[test]
fn old_tiles_stay_visible_until_new_ones_are_ready() {
    let mut app = make_app();
    app.insert_resource(HoldAll(false));
    app.insert_resource(TileStreamingSettings {
        swap_timeout_secs: 1e9,
    });
    let planet = app
        .world_mut()
        .spawn((Planet::new(50.0), TileProvider::new(holding_provider)))
        .id();
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(count::<(With<Tile>, Without<TilePending>)>(&mut app), 24);

    // a partir de ahora los tiles nuevos tardan en "cargar"
    app.world_mut().resource_mut::<HoldAll>().0 = true;
    app.world_mut()
        .spawn((Camera3d::default(), Transform::from_xyz(0.0, 0.0, 51.0)));
    for _ in 0..5 {
        app.update();
    }
    let pending = count::<With<TilePending>>(&mut app);
    let retiring = count::<With<TileRetiring>>(&mut app);
    let visible_old = count::<(With<TileRetiring>, Without<TilePending>)>(&mut app);
    let hidden_new = {
        let world = app.world_mut();
        let mut q = world.query_filtered::<&Visibility, With<TilePending>>();
        q.iter(world).filter(|v| **v == Visibility::Hidden).count()
    };
    println!(
        "cargando: pending={pending} (ocultos {hidden_new}) retiring={retiring} (visibles {visible_old})"
    );
    assert!(pending > 0 && hidden_new == pending);
    assert!(retiring > 0 && visible_old == retiring);
    // las otras 5 caras siguen con sus 4 tiles visibles + la cara Front con su tile viejo
    let stats = *app.world().get::<PlanetStats>(planet).unwrap();
    println!("stats mientras carga: {stats:?}");

    // "terminó la carga"
    let world = app.world_mut();
    let held: Vec<Entity> = world
        .query_filtered::<Entity, With<TileHold>>()
        .iter(world)
        .collect();
    app.world_mut().resource_mut::<HoldAll>().0 = false;
    for e in held {
        app.world_mut().entity_mut(e).remove::<TileHold>();
    }
    for _ in 0..2 {
        app.update();
    }
    assert_eq!(count::<With<TilePending>>(&mut app), 0);
    assert_eq!(count::<With<TileRetiring>>(&mut app), 0);
    check(&mut app, "tras cargar");
    println!(
        "stats: {:?}",
        app.world().get::<PlanetStats>(planet).unwrap()
    );
}

#[test]
fn swapping_provider_rerequests_and_cleans_up() {
    let mut app = make_app();
    app.init_resource::<Requests>();
    app.insert_resource(HoldAll(false));
    let planet = app
        .world_mut()
        .spawn((Planet::new(50.0), TileProvider::new(holding_provider)))
        .id();
    for _ in 0..3 {
        app.update();
    }
    let systems_before = count::<
        With<bevy::ecs::system::RegisteredSystem<In<TileRequest>, Handle<StandardMaterial>>>,
    >(&mut app);
    assert_eq!(systems_before, 1);

    app.world_mut()
        .entity_mut(planet)
        .insert(TileProvider::new(recording_provider));
    app.update();
    assert_eq!(
        app.world().resource::<Requests>().0.len(),
        24,
        "re-pide todos los tiles"
    );
    let systems = count::<
        With<bevy::ecs::system::RegisteredSystem<In<TileRequest>, Handle<StandardMaterial>>>,
    >(&mut app);
    assert_eq!(systems, 1, "el sistema viejo se borró");

    app.world_mut().entity_mut(planet).despawn();
    app.update();
    let systems = count::<
        With<bevy::ecs::system::RegisteredSystem<In<TileRequest>, Handle<StandardMaterial>>>,
    >(&mut app);
    assert_eq!(systems, 0);
}

// ------------------------------------------------------------------------------------------
// Tierra (radio 6.378.137 m) + origen flotante
// ------------------------------------------------------------------------------------------

#[test]
fn earth_radius_with_floating_origin() {
    const R: f32 = 6_378_137.0;
    let mut app = make_app();
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins(super::viewer::viewer_plugin);
    app.add_plugins(super::origin::origin_plugin);
    let planet = app
        .world_mut()
        .spawn(Planet::new(R).with_min_quad_size(1.0))
        .id();
    let p = app.world().get::<Planet>(planet).unwrap().clone();
    println!(
        "max_depth = {}, quad mas chico = {:.3} m",
        p.lod.max_depth,
        p.min_quad_size()
    );
    assert_eq!(p.lod.max_depth, 21);

    for _ in 0..3 {
        app.update();
    }
    // zoom hasta el piso: 2 radios -> ~1 m son ~125 "líneas" de rueda
    for _ in 0..200 {
        app.world_mut()
            .write_message(bevy::input::mouse::MouseWheel {
                unit: bevy::input::mouse::MouseScrollUnit::Line,
                x: 0.0,
                y: 1.0,
                window: Entity::PLACEHOLDER,
                phase: bevy::input::touch::TouchPhase::Moved,
            });
        app.update();
    }
    for _ in 0..3 {
        app.update();
    }

    let world = app.world_mut();
    let mut cams = world.query::<(&PlanetCamera, &GlobalTransform)>();
    let (cam, cam_gt) = cams.single(world).unwrap();
    let altitude = cam.altitude.unwrap();
    let cam_pos = cam_gt.translation();
    let planet_t = world.get::<GlobalTransform>(planet).unwrap().translation();
    let stats = *world.get::<PlanetStats>(planet).unwrap();
    println!("altura = {altitude:.3} m | camara en {cam_pos} | planeta en {planet_t} | {stats:?}");
    // la cámara se queda cerca del origen (precisión f32 alta)
    assert!(cam_pos.abs().max_element() < 500.0);
    // y el planeta está donde tiene que estar
    assert!(((cam_pos - planet_t).length() as f64 - (R as f64 + altitude as f64)).abs() < 1.0);
    assert!(altitude < 2.0);
    assert_eq!(stats.max_zoom, 21);

    // el tile más cercano a la cámara tiene coordenadas de render CHICAS (=> sin temblor)
    let mut tiles = world.query::<(&Tile, &GlobalTransform)>();
    let (tile, gt) = tiles
        .iter(world)
        .min_by(|a, b| {
            let da = a.1.translation().distance(cam_pos);
            let db = b.1.translation().distance(cam_pos);
            da.total_cmp(&db)
        })
        .unwrap();
    println!(
        "tile más cercano: zoom {} en {} (distancia {:.2} m)",
        tile.zoom_level,
        gt.translation(),
        gt.translation().distance(cam_pos)
    );
    assert_eq!(tile.zoom_level, 21);
    assert!(gt.translation().distance(cam_pos) < 50.0);
    assert!(gt.translation().abs().max_element() < 600.0);
}

/// Cámara PROPIA del usuario (sin PlanetCamera) en coordenadas absolutas de la Tierra:
/// el origen flotante se engancha solo y la deja cerca de (0,0,0).
#[test]
fn floating_origin_auto_attaches_to_user_camera() {
    const R: f32 = 6_378_137.0;
    let mut app = make_app();
    app.add_plugins(super::origin::origin_plugin);
    let planet = app.world_mut().spawn(Planet::new(R)).id();
    let cam = app
        .world_mut()
        .spawn((Camera3d::default(), Transform::from_xyz(0.0, R + 10.0, 0.0)))
        .id();
    for _ in 0..3 {
        app.update();
    }
    let world = app.world();
    assert!(world.get::<FloatingOrigin>(cam).is_some());
    let c = world.get::<Transform>(cam).unwrap().translation;
    let p = world.get::<Transform>(planet).unwrap().translation;
    let offset = world.resource::<FloatingOriginOffset>().0;
    println!("camara {c} | planeta {p} | offset {offset}");
    assert!(c.length() < 1.0);
    assert!(((c - p).length() - (R + 10.0)).abs() < 1e-3); // relativo intacto
    assert!((offset + p.as_dvec3()).length() < 1e-6); // real = render + offset

    // la cámara sigue moviéndose (como un fly-cam): +2 km
    app.world_mut()
        .get_mut::<Transform>(cam)
        .unwrap()
        .translation
        .x += 2000.0;
    app.update();
    let world = app.world();
    let c2 = world.get::<Transform>(cam).unwrap().translation;
    let p2 = world.get::<Transform>(planet).unwrap().translation;
    println!("tras moverse 2 km: camara {c2} | planeta {p2}");
    assert!(c2.length() < 1.0);
    assert!((((c2 - p2) - (c - p)).length() - 2000.0).abs() < 1e-3);
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|--------------------------------------------------|PROVEEDOR DE ALTURAS|------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

use bevy::{ecs::system::RunSystemOnce, math::DVec3};

#[derive(Resource, Default)]
struct HeightRequests(Vec<TileRequest>);

/// Altura = 2 + x de la dirección (varía por vértice).
fn sloped_heights(In(req): In<TileRequest>, mut log: ResMut<HeightRequests>) -> Vec<f32> {
    log.0.push(req);
    (0..req.vertex_count())
        .map(|i| 2.0 + req.vertex_dir(i).x as f32)
        .collect()
}

fn constant_heights(In(req): In<TileRequest>, h: Res<ConstHeight>) -> Option<Vec<f32>> {
    (h.0 != 0.0).then(|| vec![h.0; req.vertex_count()])
}

#[derive(Resource)]
struct ConstHeight(f32);

fn wrong_length(In(_): In<TileRequest>) -> Vec<f32> {
    vec![1.0; 5]
}

/// Distancia al centro del planeta (en el origen) de los vértices de la GRILLA de cada tile.
/// Devuelve (tile, distancias, direcciones).
fn grid_vertices(app: &mut App) -> Vec<(Tile, Vec<f32>, Vec<Vec3>)> {
    let world = app.world_mut();
    let mut q = world.query_filtered::<(&Tile, &Mesh3d, &GlobalTransform), Without<TileRetiring>>();
    let tiles: Vec<_> = q
        .iter(world)
        .map(|(t, m, gt)| (t.clone(), m.0.clone(), gt.translation()))
        .collect();
    let meshes = world.resource::<Assets<Mesh>>();
    tiles
        .into_iter()
        .map(|(t, m, center)| {
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) =
                meshes.get(&m).unwrap().attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!()
            };
            let n = (t.resolution as usize).pow(2);
            let world_pos: Vec<Vec3> = pos[..n].iter().map(|p| center + Vec3::from(*p)).collect();
            (
                t,
                world_pos.iter().map(|p| p.length()).collect(),
                world_pos.iter().map(|p| p.normalize()).collect(),
            )
        })
        .collect()
}

#[test]
fn height_provider_displaces_every_tile() {
    let mut app = make_app();
    app.init_resource::<HeightRequests>();
    let planet = app
        .world_mut()
        .spawn((Planet::new(50.0), HeightProvider::new(sloped_heights)))
        .id();
    app.world_mut()
        .spawn((Camera3d::default(), Transform::from_xyz(0.0, 0.0, 56.0)));
    for _ in 0..6 {
        app.update();
    }
    let (n, maxz) = check(&mut app, "alturas");
    assert!(maxz > 1);

    // cada tile recibió SU petición y tiene sus alturas
    let reqs = app.world().resource::<HeightRequests>().0.len();
    assert!(reqs >= n, "{reqs} < {n}");
    assert_eq!(count::<With<TileHeights>>(&mut app), n);
    let r = app.world().resource::<HeightRequests>().0[0];
    assert_eq!(r.resolution, 8);
    assert_eq!(r.vertex_count(), 64);

    // cada vértice quedó a radio + altura(dirección)
    let mut worst = 0.0f32;
    for (_, dists, dirs) in grid_vertices(&mut app) {
        for (d, dir) in dists.iter().zip(&dirs) {
            worst = worst.max((d - (50.0 + 2.0 + dir.x)).abs());
        }
    }
    println!("tiles={n} max_zoom={maxz} peticiones={reqs} error max={worst:.6}");
    assert!(worst < 1e-3);

    // consulta del terreno (interpolada desde el tile más fino)
    for dir in [
        DVec3::Z,
        DVec3::new(0.3, 0.2, 1.0),
        DVec3::NEG_X,
        DVec3::new(1.0, 1.0, 1.0),
    ] {
        let h = app
            .world_mut()
            .run_system_once(move |t: PlanetTerrain| t.height_at(planet, dir))
            .unwrap()
            .unwrap();
        let expected = 2.0 + dir.normalize().x as f32;
        println!("  terreno en {dir}: {h:.4} (esperado {expected:.4})");
        assert!((h - expected).abs() < 0.01);
    }
}

#[test]
fn removing_or_breaking_height_provider_leaves_flat_tiles() {
    let mut app = make_app();
    app.insert_resource(ConstHeight(3.0));
    let planet = app
        .world_mut()
        .spawn((Planet::new(50.0), HeightProvider::new(constant_heights)))
        .id();
    for _ in 0..3 {
        app.update();
    }
    let radius_of_all = |app: &mut App| {
        let v = grid_vertices(app);
        let (lo, hi) = v
            .iter()
            .flat_map(|(_, d, _)| d.iter().copied())
            .fold((f32::MAX, f32::MIN), |(lo, hi), d| (lo.min(d), hi.max(d)));
        (lo, hi)
    };
    let (lo, hi) = radius_of_all(&mut app);
    assert!(
        (lo - 53.0).abs() < 1e-3 && (hi - 53.0).abs() < 1e-3,
        "{lo} {hi}"
    );

    // sacar el proveedor => lisos
    app.world_mut()
        .entity_mut(planet)
        .remove::<HeightProvider>();
    app.update();
    assert_eq!(count::<With<TileHeights>>(&mut app), 0);
    let (lo, hi) = radius_of_all(&mut app);
    assert!(
        (lo - 50.0).abs() < 1e-3 && (hi - 50.0).abs() < 1e-3,
        "{lo} {hi}"
    );

    // volver a ponerlo => se vuelven a pedir
    app.world_mut()
        .entity_mut(planet)
        .insert(HeightProvider::new(constant_heights));
    app.update();
    assert_eq!(count::<With<TileHeights>>(&mut app), 24);
    let (lo, _) = radius_of_all(&mut app);
    assert!((lo - 53.0).abs() < 1e-3);

    // devolver None => liso
    app.insert_resource(ConstHeight(0.0));
    app.world_mut()
        .entity_mut(planet)
        .insert(HeightProvider::new(constant_heights));
    app.update();
    assert_eq!(count::<With<TileHeights>>(&mut app), 0);

    // largo equivocado => aviso y liso (no explota)
    app.world_mut()
        .entity_mut(planet)
        .insert(HeightProvider::new(wrong_length));
    app.update();
    assert_eq!(count::<With<TileHeights>>(&mut app), 0);
    let (lo, hi) = radius_of_all(&mut app);
    assert!((lo - 50.0).abs() < 1e-3 && (hi - 50.0).abs() < 1e-3);

    // borrar el planeta limpia todo
    app.world_mut().despawn(planet);
    app.update();
    assert_eq!(count::<With<Tile>>(&mut app), 0);
}

/// Con relieve, el LOD mide la altura desde el TERRENO: una cámara 1 m sobre una
/// meseta de 10 m tiene que pedir el mismo detalle que 1 m sobre la esfera lisa.
#[test]
fn lod_measures_altitude_from_terrain() {
    let max_zoom = |height: f32| {
        let mut app = make_app();
        app.insert_resource(ConstHeight(height));
        app.world_mut()
            .spawn((Planet::new(50.0), HeightProvider::new(constant_heights)));
        app.world_mut().spawn((
            Camera3d::default(),
            Transform::from_xyz(0.0, 0.0, 50.0 + height + 1.0),
        ));
        for _ in 0..12 {
            app.update();
        }
        check(&mut app, &format!("meseta {height}")).1
    };
    let flat = max_zoom(0.0);
    let plateau = max_zoom(10.0);
    assert_eq!(flat, plateau);
}

/// La PlanetCamera se mantiene a `altitude` sobre el terreno (no sobre la esfera).
#[test]
fn planet_camera_follows_terrain() {
    let mut app = make_app();
    app.add_plugins(super::viewer::viewer_plugin);
    app.insert_resource(super::viewer::PlanetViewerSettings {
        auto_camera: false,
        auto_light: false,
        hud: false,
    });
    app.add_plugins((bevy::input::InputPlugin, super::origin::origin_plugin));
    app.insert_resource(ConstHeight(5.0));
    let planet = app
        .world_mut()
        .spawn((Planet::new(50.0), HeightProvider::new(constant_heights)))
        .id();
    let cam = app
        .world_mut()
        .spawn(PlanetCamera {
            altitude: Some(1.0),
            ..PlanetCamera::new(planet)
        })
        .id();
    for _ in 0..12 {
        app.update();
    }
    let world = app.world_mut();
    let c = world.get::<GlobalTransform>(cam).unwrap().translation();
    let p = world.get::<GlobalTransform>(planet).unwrap().translation();
    let pc = world.get::<PlanetCamera>(cam).unwrap();
    println!(
        "distancia al centro {:.4}, terreno {:.4}",
        c.distance(p),
        pc.ground
    );
    assert!((pc.ground - 5.0).abs() < 1e-3);
    assert!((c.distance(p) - 56.0).abs() < 1e-2);
}
