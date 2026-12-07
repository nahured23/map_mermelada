/*
|------------------------------------------------------------------------------------------------------------------------|
|----------------------------------------------------|PAGINA DE TEST|----------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

use bevy::{
    asset::RenderAssetUsages,
    math::{DVec2, DVec3},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use super::qsc::prelude::*;

/// Esto es TODO lo que hace falta: el plugin crea caras, tiles, cámara, luz y HUD solo.
/// `TileProvider` es la función que le da el material a cada tile.
/// `HeightProvider` es la función que le da la altura a cada vértice del tile.
fn init(mut commands: Commands) {
    // La Tierra: radio ecuatorial 6.378.137 m (1 unidad = 1 metro).
    // `with_min_quad_size(1.0)` => el zoom llega hasta quads de ~1 m (max_depth 21).
    commands.spawn((
        Planet::new(EARTH_RADIUS).with_min_quad_size(1.0),
        TileProvider::new(procedural_tiles),
        HeightProvider::new(procedural_heights),
    ));

    // Otras opciones:
    // commands.spawn((Planet::new(50.0), TileProvider::new(procedural_tiles))); // planeta chico
    // commands.spawn(Planet::new(50.0));                                     // colores de debug
    // commands.spawn((Planet::new(50.0), HeightProvider::new(procedural_heights))); // relieve + debug
    // commands.spawn((Planet::new(50.0), TileProvider::new(image_tiles)));   // imágenes de disco
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|---------------------------------------------------|PROVEEDORES DE TILES|-----------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Radio ecuatorial de la Tierra (WGS84), en metros.
pub const EARTH_RADIUS: f32 = 6_378_137.0;

/// Altura máxima de las montañas en la Tierra (el Everest). Se escala con el radio.
const MOUNTAIN_HEIGHT: f64 = 800_848.0;

/// Octavas FIJAS del relieve: suficientes para llegar a ~1 m en la Tierra. Fijas (y no
/// según el zoom) para que un mismo punto tenga la misma altura en todos los niveles:
/// así no "salta" el terreno cuando un tile se subdivide.
const HEIGHT_OCTAVES: u32 = 22;

/// Relieve 0..1 en una dirección de la esfera (< 0.5 = océano). Lo usan la textura Y las
/// alturas => los colores coinciden con las montañas.
/// fbm con ganancia 0.55 (un poco más rugoso que 0.5, para que se noten las montañas).
fn terrain01(dir: DVec3) -> f32 {
    let p = dir * 2.0;
    let (mut sum, mut amp, mut freq, mut norm) = (0.0f32, 0.5f32, 1.0f64, 0.0f32);
    for _ in 0..HEIGHT_OCTAVES {
        sum += value_noise(p * freq) * amp;
        norm += amp;
        amp *= 0.55;
        freq *= 2.0;
    }
    sum / norm
}

/// 0..1 -> metros sobre el nivel del mar. El océano queda plano (en 0).
fn terrain_meters(h01: f32, radius: f32) -> f32 {
    let land = ((h01 - 0.5) / 0.3).max(0.0) as f64;
    (land * land * MOUNTAIN_HEIGHT * radius as f64 / EARTH_RADIUS as f64) as f32
}

/// EJEMPLO DE ALTURAS: devuelve UNA altura por vértice de la grilla del tile.
/// * largo = `req.vertex_count()` (resolution², 64 por defecto)
/// * orden fila por fila: el vértice `i` está en `req.vertex_uv(i)` / `req.vertex_dir(i)`
/// * en metros (unidades del radio), 0 = sobre la esfera
///
/// Acá se usa la versión CON BORDE (`(resolution + 2)²`): el vértice extra de cada lado no
/// se dibuja, solo sirve para que las normales (la iluminación) no muestren costuras.
/// Para la versión simple, cambiá `vertex_count_with_border` / `vertex_dir_with_border`
/// por `vertex_count` / `vertex_dir`.
fn procedural_heights(In(req): In<TileRequest>) -> Vec<f32> {
    (0..req.vertex_count_with_border())
        .map(|i| terrain_meters(terrain01(req.vertex_dir_with_border(i)), req.radius))
        .collect()
}

/// EJEMPLO DE ALTURAS desde una imagen en escala de grises de `resolution x resolution`
/// (`assets/heights/{cara}/{zoom}/{x}_{y}.png`), cargada de forma SÍNCRONA para simplificar.
/// Píxel (px, py) => índice `py * resolution + px`. Blanco = `MOUNTAIN_HEIGHT`.
#[allow(dead_code)]
fn image_heights(In(req): In<TileRequest>) -> Option<Vec<f32>> {
    let path = format!(
        "assets/heights/{}/{}/{}_{}.png",
        req.face_name(),
        req.zoom,
        req.x,
        req.y
    );
    let bytes = std::fs::read(&path).ok()?; // sin archivo => tile liso
    let image = Image::from_buffer(
        &bytes,
        bevy::image::ImageType::Extension("png"),
        default(),
        false,
        default(),
        RenderAssetUsages::default(),
    )
    .ok()?;
    let res = req.resolution;
    if image.width() != res || image.height() != res {
        warn!("{path}: tiene que medir {res}x{res}");
        return None;
    }
    let mut heights = Vec::with_capacity(req.vertex_count());
    for py in 0..res {
        for px in 0..res {
            let c = image.get_color_at(px, py).ok()?.to_linear();
            heights.push(c.red * MOUNTAIN_HEIGHT as f32);
        }
    }
    Some(heights)
}

/// Píxeles por lado de la textura de cada tile.
const TEX_SIZE: u32 = 32;

/// EJEMPLO 1: generación procedural.
/// Recibe (cara, x, y, zoom) y devuelve un material con una textura generada en CPU.
/// Usa `req.sphere_dir_f64(uv)` => el ruido es continuo entre tiles, caras y niveles,
/// y en f64 sigue siendo preciso con zoom 21 sobre la Tierra (en f32 sería ruido blanco).
fn procedural_tiles(
    In(req): In<TileRequest>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) -> Handle<StandardMaterial> {
    let mut data = Vec::with_capacity((TEX_SIZE * TEX_SIZE * 4) as usize);

    for py in 0..TEX_SIZE {
        for px in 0..TEX_SIZE {
            // centro del píxel en uv local del tile (igual que el UV_0 del mesh)
            let uv = DVec2::new(
                (px as f64 + 0.5) / TEX_SIZE as f64,
                (py as f64 + 0.5) / TEX_SIZE as f64,
            );
            let dir = req.sphere_dir_f64(uv);
            let p = dir * 2.0;
            let height = terrain01(dir); // el mismo relieve que `procedural_heights`
            // detalle a la escala de ESTE tile: así siempre hay textura, por más zoom que haya
            // (la altura sola, a 5 m de tile, es un único color)
            let detail = fbm(p, req.zoom.saturating_sub(1) as u32, 5);
            data.extend_from_slice(&terrain_color(height, 0.75 + 0.5 * detail));
        }
    }

    let image = Image::new(
        Extent3d {
            width: TEX_SIZE,
            height: TEX_SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );

    materials.add(StandardMaterial {
        base_color_texture: Some(images.add(image)),
        perceptual_roughness: 0.9,
        ..default()
    })
}

/// EJEMPLO 2: cargar una imagen de disco por tile.
/// Ruta: `assets/tiles/<cara>/<zoom>/<x>_<y>.png`
/// `wait_for` hace que el tile viejo siga visible hasta que la imagen termine de cargar.
#[allow(dead_code)]
fn image_tiles(
    In(req): In<TileRequest>,
    asset_server: Res<AssetServer>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) -> TileResponse<StandardMaterial> {
    let path = format!(
        "tiles/{}/{}/{}_{}.png",
        req.face_name(),
        req.zoom,
        req.x,
        req.y
    );
    let texture: Handle<Image> = asset_server.load(path);
    let material = materials.add(StandardMaterial {
        base_color_texture: Some(texture.clone()),
        perceptual_roughness: 0.9,
        ..default()
    });
    TileResponse::new(material).wait_for(&texture)
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|---------------------------------------------------------|RUIDO|--------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

fn hash(p: IVec3) -> f32 {
    let mut h = (p.x as u32).wrapping_mul(0x8da6_b343)
        ^ (p.y as u32).wrapping_mul(0xd816_3841)
        ^ (p.z as u32).wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 0x00ff_ffff as f32
}

/// Value noise 3D (0..1). Entrada en f64: la parte entera se usa para el hash y solo la
/// fracción baja a f32, así no se pierde precisión con frecuencias altísimas.
fn value_noise(p: DVec3) -> f32 {
    let i = p.floor();
    let f = (p - i).as_vec3();
    let i = IVec3::new(i.x as i64 as i32, i.y as i64 as i32, i.z as i64 as i32);
    let s = f * f * (Vec3::splat(3.0) - 2.0 * f); // smoothstep
    let c = |x, y, z| hash(i + IVec3::new(x, y, z));
    let x00 = c(0, 0, 0) + (c(1, 0, 0) - c(0, 0, 0)) * s.x;
    let x10 = c(0, 1, 0) + (c(1, 1, 0) - c(0, 1, 0)) * s.x;
    let x01 = c(0, 0, 1) + (c(1, 0, 1) - c(0, 0, 1)) * s.x;
    let x11 = c(0, 1, 1) + (c(1, 1, 1) - c(0, 1, 1)) * s.x;
    let y0 = x00 + (x10 - x00) * s.y;
    let y1 = x01 + (x11 - x01) * s.y;
    y0 + (y1 - y0) * s.z
}

/// Suma de `octaves` octavas empezando en la octava `first` (0..1 aprox).
fn fbm(p: DVec3, first: u32, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut norm) = (0.0f32, 0.5f32, 2f64.powi(first as i32), 0.0f32);
    for _ in 0..octaves {
        sum += value_noise(p * freq) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm
}

fn terrain_color(h: f32, shade: f32) -> [u8; 4] {
    let c = match h {
        h if h < 0.47 => Color::srgb(0.05, 0.15, 0.45), // océano profundo
        h if h < 0.50 => Color::srgb(0.10, 0.35, 0.65), // costa
        h if h < 0.52 => Color::srgb(0.80, 0.75, 0.50), // arena
        h if h < 0.60 => Color::srgb(0.20, 0.50, 0.15), // pasto
        h if h < 0.68 => Color::srgb(0.35, 0.30, 0.20), // montaña
        _ => Color::srgb(0.95, 0.95, 0.97),             // nieve
    };
    let c = c.to_srgba();
    Color::srgb(c.red * shade, c.green * shade, c.blue * shade)
        .to_srgba()
        .to_u8_array()
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|--------------------------------------------------------|PLUGIN|--------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

pub fn testing_plugin(app: &mut App) {
    app.add_systems(Startup, init);
}
