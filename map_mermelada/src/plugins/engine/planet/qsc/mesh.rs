/*
|------------------------------------------------------------------------------------------------------------------------|
|--------------------------------------------------------|MESH|----------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

use bevy::{
    asset::RenderAssetUsages,
    math::{DVec2, DVec3, U64Vec2},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

use super::{face::CubeFace, tile::Tile};

/// Largo de la "pollera" (skirt) de cada tile, en fracciones de un quad.
/// Tapa las grietas que aparecen entre tiles vecinos de distinto nivel (T-junctions).
/// 0.0 = sin polleras.
pub const SKIRT_FACTOR: f64 = 0.5;

/// Mesh de un tile + dónde va: los vértices son RELATIVOS a `center`.
pub struct TileMesh {
    pub mesh: Mesh,
    /// Centro del tile en espacio local del planeta => `Transform::from_translation(center)`.
    pub center: Vec3,
}

/// Genera el mesh a partir del componente Tile (+ alturas opcionales, ver `generate_tile_mesh`).
pub fn generate_grid(tile: &Tile, heights: Option<&[f32]>) -> TileMesh {
    generate_tile_mesh(
        tile.orientation,
        tile.position,
        tile.zoom_level as u32,
        tile.resolution as u32,
        tile.radio,
        heights,
    )
}

/// Formato de un array de alturas para una grilla de `resolution` vértices por lado.
/// * `resolution²` valores           -> `Some(false)` (normal)
/// * `(resolution + 2)²` valores     -> `Some(true)`  (con 1 vértice de BORDE extra por lado,
///   que solo se usa para calcular normales sin costuras de iluminación entre tiles)
/// * otro largo                      -> `None` (inválido)
pub fn height_layout(len: usize, resolution: u32) -> Option<bool> {
    let res = resolution.max(2) as usize;
    if len == res * res {
        Some(false)
    } else if len == (res + 2) * (res + 2) {
        Some(true)
    } else {
        None
    }
}

/// Genera el mesh de UN tile del quadtree.
/// * `coord`      posición del tile en su nivel (0 .. 2^zoom_level - 1) en u y v
/// * `zoom_level` profundidad del tile
/// * `resolution` vértices por lado
/// * `heights`    alturas por vértice (ver `height_layout`), en las mismas unidades que el
///   radio: 0 = sobre la esfera, positivo = hacia afuera, negativo = hacia adentro.
///   Orden fila por fila: índice = `pv * resolution + pu` (pu sobre u, pv sobre v), igual
///   que el UV_0 del mesh. `None` (o largo inválido) = esfera lisa.
///
/// PRECISIÓN (planetas grandes, p. ej. la Tierra): todo se calcula en f64 y los vértices
/// se guardan RELATIVOS al centro del tile. Un f32 a 6.378.137 m solo tiene ~0,5 m de
/// precisión, pero relativo al centro del tile tiene precisión sub-milimétrica.
/// La referencia es el centro YA redondeado a f32, así vértice = centro_f32 + relativo es
/// exacto y los bordes de tiles vecinos coinciden (sin grietas).
pub fn generate_tile_mesh(
    orientation: CubeFace,
    coord: U64Vec2,
    zoom_level: u32,
    resolution: u32,
    radius: f32,
    heights: Option<&[f32]>,
) -> TileMesh {
    let res = resolution.max(2);
    let r = res as i64;
    let radius_d = radius as f64;
    let div = (1u64 << zoom_level) as f64; // cantidad de tiles por lado en este nivel
    let step = 1.0 / (res - 1) as f64; // paso entre vértices dentro del tile (0..1)

    // punto de la esfera (f64, sin radio) para un uv local del tile
    let sphere_at = |lu: f64, lv: f64| -> DVec3 {
        let face_u = (coord.x as f64 + lu) / div;
        let face_v = (coord.y as f64 + lv) / div;
        spherize_d(cube_point_d(
            orientation,
            face_u * 2.0 - 1.0,
            face_v * 2.0 - 1.0,
        ))
    };

    let center = (sphere_at(0.5, 0.5) * radius_d).as_vec3();
    let reference = center.as_dvec3();

    // ---------------- alturas ----------------
    let heights = heights.and_then(|h| height_layout(h.len(), res).map(|border| (h, border)));
    let border = heights.is_some_and(|(_, b)| b);
    // rango de vértices calculados: con borde, uno más de cada lado (solo para normales)
    let (lo, hi) = if border { (-1, r) } else { (0, r - 1) };
    let width = (hi - lo + 1) as usize;
    let height_at = |pu: i64, pv: i64| -> f64 {
        match heights {
            None => 0.0,
            Some((h, border)) => {
                let (stride, off) = if border { (r + 2, 1) } else { (r, 0) };
                h[((pv + off) * stride + pu + off) as usize] as f64
            }
        }
    };

    // posiciones (f64, relativas al centro) y direcciones radiales de TODA la grilla
    let mut rel: Vec<DVec3> = Vec::with_capacity(width * width);
    let mut radial: Vec<DVec3> = Vec::with_capacity(width * width);
    for pv in lo..=hi {
        for pu in lo..=hi {
            let dir = sphere_at(pu as f64 * step, pv as f64 * step).normalize();
            rel.push(dir * (radius_d + height_at(pu, pv)) - reference);
            radial.push(dir);
        }
    }
    let at = |pu: i64, pv: i64| {
        ((pv.clamp(lo, hi) - lo) as usize) * width + (pu.clamp(lo, hi) - lo) as usize
    };

    let count = (res * res + 4 * res) as usize; // grilla + 4 polleras
    let mut positions: Vec<Vec3> = Vec::with_capacity(count);
    let mut normals: Vec<Vec3> = Vec::with_capacity(count);
    let mut uvs: Vec<Vec2> = Vec::with_capacity(count);
    let mut radials: Vec<Vec3> = Vec::with_capacity(count);

    for pv in 0..r {
        for pu in 0..r {
            let i = at(pu, pv);
            let up = radial[i];
            let normal = if heights.is_none() {
                up // esfera lisa: la normal es la dirección radial (exacta, sin costuras)
            } else {
                // diferencias centrales (en el borde sin datos extra: de un solo lado)
                let du = rel[at(pu + 1, pv)] - rel[at(pu - 1, pv)];
                let dv = rel[at(pu, pv + 1)] - rel[at(pu, pv - 1)];
                let n = du.cross(dv).normalize_or(up);
                if n.dot(up) < 0.0 { -n } else { n }
            };
            positions.push(rel[i].as_vec3());
            normals.push(normal.as_vec3());
            uvs.push(Vec2::new(
                (pu as f64 * step) as f32,
                (pv as f64 * step) as f32,
            ));
            radials.push(up.as_vec3());
        }
    }

    let mut indices = grid_indices(res);

    // ---------------- polleras ----------------
    if SKIRT_FACTOR > 0.0 {
        let quad_arc = radius_d * std::f64::consts::FRAC_PI_2 / div * step;
        let idx = |pu: u32, pv: u32| pv * res + pu;

        let edges: [Vec<u32>; 4] = [
            (0..res).map(|i| idx(i, 0)).collect(),       // v = 0
            (0..res).map(|i| idx(i, res - 1)).collect(), // v = 1
            (0..res).map(|i| idx(0, i)).collect(),       // u = 0
            (0..res).map(|i| idx(res - 1, i)).collect(), // u = 1
        ];

        for edge in edges {
            // con relieve, el vecino de otro nivel puede quedar más arriba/abajo:
            // la pollera se alarga lo que más cambia la altura entre dos vértices del borde
            let relief = edge
                .windows(2)
                .map(|w| {
                    let a = rel[at((w[0] % res) as i64, (w[0] / res) as i64)] + reference;
                    let b = rel[at((w[1] % res) as i64, (w[1] / res) as i64)] + reference;
                    (a.length() - b.length()).abs()
                })
                .fold(0.0, f64::max);
            let skirt = (quad_arc * SKIRT_FACTOR + relief) as f32;

            let base = positions.len() as u32;
            for &i in &edge {
                let i = i as usize;
                let (p, n, uv, up) = (positions[i], normals[i], uvs[i], radials[i]);
                positions.push(p - up * skirt); // hacia el centro del planeta
                normals.push(n); // misma normal => se ilumina igual que la superficie
                uvs.push(uv);
            }
            for k in 0..res - 1 {
                let (a, b) = (edge[k as usize], edge[k as usize + 1]);
                let (sa, sb) = (base + k, base + k + 1);
                // ambas caras (así no importa de qué lado se mire la grieta)
                indices.extend_from_slice(&[a, sa, b, b, sa, sb, a, b, sa, b, sb, sa]);
            }
        }
    }

    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices));

    TileMesh { mesh, center }
}

/// Índices de la grilla (winding antihorario visto desde afuera del planeta).
/// u32 para que resoluciones altas + polleras no desborden u16.
pub fn grid_indices(resolution: u32) -> Vec<u32> {
    let row = resolution;
    let mut p_index: Vec<u32> = Vec::with_capacity(((resolution - 1).pow(2) * 6) as usize);

    for x in 0..row - 1 {
        for y in 0..row - 1 {
            let top_left = y * row + x; //A
            let top_right = top_left + 1; //B
            let bottom_left = (y + 1) * row + x; //C
            let bottom_right = bottom_left + 1; //D
            p_index.extend_from_slice(&[
                top_right,
                bottom_left,
                top_left,
                bottom_left,
                top_right,
                bottom_right,
            ]);
        }
    }
    p_index
}

/// Punto sobre el cubo [-1,1]^3 para (d_u, d_v) en -1..1.
/// Usa `CubeFace::basis()` => una sola fuente de verdad para mesh y quadtree.
pub fn cube_point(orientation: CubeFace, d_u: f32, d_v: f32) -> Vec3 {
    let (normal, u_axis, v_axis) = orientation.basis();
    normal + u_axis * d_u + v_axis * d_v
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|------------------------------------------------|CUBO <-> ESFERA|-------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// `cube_point` en f64.
pub fn cube_point_d(orientation: CubeFace, d_u: f64, d_v: f64) -> DVec3 {
    let (normal, u_axis, v_axis) = orientation.basis();
    normal.as_dvec3() + u_axis.as_dvec3() * d_u + v_axis.as_dvec3() * d_v
}

/// `spherize` en f64 (misma fórmula).
pub fn spherize_d(v: DVec3) -> DVec3 {
    let calk = |a: f64, b: f64, c: f64| {
        let (qb, qc) = (b * b, c * c);
        a * (1.0 - qb / 2.0 - qc / 2.0 + qb * qc / 3.0).sqrt()
    };
    DVec3::new(
        calk(v.x, v.y, v.z),
        calk(v.y, v.x, v.z),
        calk(v.z, v.x, v.y),
    )
}

/// Cubo -> esfera.
pub fn spherize(v: Vec3) -> Vec3 {
    let x = spherize_calk(v.x, v.y, v.z);
    let y = spherize_calk(v.y, v.x, v.z);
    let z = spherize_calk(v.z, v.x, v.y);
    Vec3::new(x, y, z)
}

pub fn spherize_calk(a: f32, b: f32, c: f32) -> f32 {
    let qb: f32 = b * b;
    let qc: f32 = c * c;
    a * (1.0 - (qb / 2.0) - (qc / 2.0) + ((qb * qc) / 3.0)).sqrt()
}

/// Esfera -> cubo: inversa EXACTA de `spherize` para las dos componentes NO dominantes.
/// `a`, `b` = componentes del punto unitario sobre los ejes u y v de la cara.
/// Devuelve (d_u, d_v) en -1..1.
/// Se calcula en f64 porque la fórmula pierde precisión cerca del centro de la cara.
pub fn cubize_pair(a: f32, b: f32) -> (f32, f32) {
    let (s, t) = cubize_pair_d(a as f64, b as f64);
    (s as f32, t as f32)
}

/// `cubize_pair` en f64.
pub fn cubize_pair_d(a: f64, b: f64) -> (f64, f64) {
    let a2 = a * a * 2.0;
    let b2 = b * b * 2.0;
    let inner = -a2 + b2 - 3.0;
    let inner_sqrt = -((inner * inner) - 12.0 * a2).sqrt();

    let s = if a == 0.0 {
        0.0
    } else {
        (inner_sqrt + a2 - b2 + 3.0).max(0.0).sqrt() * std::f64::consts::FRAC_1_SQRT_2
    };
    let t = if b == 0.0 {
        0.0
    } else {
        (inner_sqrt - a2 + b2 + 3.0).max(0.0).sqrt() * std::f64::consts::FRAC_1_SQRT_2
    };

    (s.min(1.0).copysign(a), t.min(1.0).copysign(b))
}

/// Dirección (desde el centro, en espacio local del planeta) -> uv 0..1 de la cara dada.
/// No chequea que la dirección caiga en esa cara.
pub fn sphere_to_face_uv(orientation: CubeFace, dir: Vec3) -> Vec2 {
    let (_, u_axis, v_axis) = orientation.basis();
    let dir = dir.normalize();
    let (d_u, d_v) = cubize_pair(dir.dot(u_axis), dir.dot(v_axis));
    Vec2::new((d_u + 1.0) * 0.5, (d_v + 1.0) * 0.5)
}

/// `sphere_to_face_uv` en f64 (preciso con zoom profundo en planetas grandes).
pub fn sphere_to_face_uv_d(orientation: CubeFace, dir: DVec3) -> DVec2 {
    let (_, u_axis, v_axis) = orientation.basis();
    let dir = dir.normalize();
    let (d_u, d_v) = cubize_pair_d(dir.dot(u_axis.as_dvec3()), dir.dot(v_axis.as_dvec3()));
    DVec2::new((d_u + 1.0) * 0.5, (d_v + 1.0) * 0.5)
}

/// Cara del cubo en la que cae una dirección (la del eje dominante).
pub fn face_of_dir(dir: DVec3) -> CubeFace {
    let a = dir.abs();
    if a.x >= a.y && a.x >= a.z {
        if dir.x >= 0.0 {
            CubeFace::Left
        } else {
            CubeFace::Right
        }
    } else if a.y >= a.z {
        if dir.y >= 0.0 {
            CubeFace::Up
        } else {
            CubeFace::Down
        }
    } else if dir.z >= 0.0 {
        CubeFace::Front
    } else {
        CubeFace::Back
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cubize_is_inverse_of_spherize() {
        for face in CubeFace::ALL {
            for i in 0..=20 {
                for j in 0..=20 {
                    let uv = Vec2::new(i as f32 / 20.0, j as f32 / 20.0);
                    let p = spherize(cube_point(face, uv.x * 2.0 - 1.0, uv.y * 2.0 - 1.0));
                    let back = sphere_to_face_uv(face, p);
                    assert!(
                        (back - uv).abs().max_element() < 1e-4,
                        "{face:?} {uv} -> {back}"
                    );
                }
            }
        }
    }

    #[test]
    fn triangles_face_outwards() {
        for face in CubeFace::ALL {
            let TileMesh { mesh, center } =
                generate_tile_mesh(face, U64Vec2::ZERO, 0, 4, 1.0, None);
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!()
            };
            let idx = grid_indices(4);
            for t in idx.chunks(3) {
                let (a, b, c) = (
                    center + Vec3::from(pos[t[0] as usize]),
                    center + Vec3::from(pos[t[1] as usize]),
                    center + Vec3::from(pos[t[2] as usize]),
                );
                let n = (b - a).cross(c - a);
                assert!(n.dot((a + b + c) / 3.0) > 0.0, "{face:?}");
            }
        }
    }

    /// Radio de la Tierra, zoom 22: los bordes de dos tiles vecinos tienen que coincidir
    /// al milímetro (en f32 absoluto el error sería de ~0,5 m).
    #[test]
    fn earth_radius_neighbours_match() {
        const R: f32 = 6_378_137.0;
        let z = 22;
        let x = (1u64 << z) / 2 + 12_345;
        let y = (1u64 << z) / 3;
        let positions = |coord: U64Vec2| {
            let TileMesh { mesh, center } =
                generate_tile_mesh(CubeFace::Front, coord, z, 8, R, None);
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!()
            };
            pos[..64]
                .iter()
                .map(|p| center.as_dvec3() + Vec3::from(*p).as_dvec3())
                .collect::<Vec<DVec3>>()
        };
        let a = positions(U64Vec2::new(x, y));
        let b = positions(U64Vec2::new(x + 1, y));
        let mut worst = 0.0f64;
        for row in 0..8 {
            // borde derecho de A (pu = 7) contra borde izquierdo de B (pu = 0)
            worst = worst.max(a[row * 8 + 7].distance(b[row * 8]));
        }
        let quad = a[0].distance(a[1]);
        println!("Tierra z{z}: quad = {quad:.3} m, error en el borde = {worst:.6} m");
        assert!(worst < 0.002, "{worst}");
        // los vértices relativos son chicos (precisión f32 alta)
        assert!(a[0].distance(a[63]) < 10.0);
    }

    fn positions_of(mesh: &Mesh) -> Vec<Vec3> {
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!()
        };
        pos.iter().map(|p| Vec3::from(*p)).collect()
    }

    fn normals_of(mesh: &Mesh) -> Vec<Vec3> {
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(n)) =
            mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!()
        };
        n.iter().map(|p| Vec3::from(*p)).collect()
    }

    /// Las alturas mueven cada vértice sobre su dirección radial, en el orden fila por fila.
    #[test]
    fn heights_displace_vertices() {
        let res = 5u32;
        let coord = U64Vec2::new(1, 2);
        // altura distinta por vértice: 0.1 * índice
        let heights: Vec<f32> = (0..res * res).map(|i| i as f32 * 0.1).collect();
        let flat = generate_tile_mesh(CubeFace::Up, coord, 2, res, 10.0, None);
        let tall = generate_tile_mesh(CubeFace::Up, coord, 2, res, 10.0, Some(&heights));
        let (pf, pt) = (positions_of(&flat.mesh), positions_of(&tall.mesh));
        for i in 0..(res * res) as usize {
            let f = flat.center + pf[i];
            let t = tall.center + pt[i];
            assert!((f.length() - 10.0).abs() < 1e-4);
            assert!((t.length() - (10.0 + heights[i])).abs() < 1e-4, "{i}");
            assert!(f.normalize().dot(t.normalize()) > 0.999_999); // misma dirección
        }
        // pv = 0, pu = 1 -> índice 1 (fila por fila sobre u)
        let uv = Vec2::new(0.25, 0.0);
        let Some(bevy::mesh::VertexAttributeValues::Float32x2(uvs)) =
            tall.mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!()
        };
        assert_eq!(Vec2::from(uvs[1]), uv);

        // largo inválido => esfera lisa
        let bad = generate_tile_mesh(CubeFace::Up, coord, 2, res, 10.0, Some(&[1.0; 3]));
        assert_eq!(positions_of(&bad.mesh), pf);
    }

    /// Altura constante => normales radiales. Con borde ((res+2)²) también.
    #[test]
    fn height_normals() {
        let res = 6u32;
        for len in [res * res, (res + 2) * (res + 2)] {
            let heights = vec![3.0f32; len as usize];
            let tm = generate_tile_mesh(
                CubeFace::Back,
                U64Vec2::new(3, 1),
                3,
                res,
                20.0,
                Some(&heights),
            );
            let (p, n) = (positions_of(&tm.mesh), normals_of(&tm.mesh));
            for i in 0..(res * res) as usize {
                let world = tm.center + p[i];
                assert!((world.length() - 23.0).abs() < 1e-4);
                assert!(
                    n[i].dot(world.normalize()) > 0.999,
                    "len {len} i {i}: {}",
                    n[i]
                );
            }
        }
        assert_eq!(height_layout(36, 6), Some(false));
        assert_eq!(height_layout(64, 6), Some(true));
        assert_eq!(height_layout(40, 6), None);
    }

    #[test]
    fn face_of_dir_matches_basis() {
        for face in CubeFace::ALL {
            let (normal, u, v) = face.basis();
            let dir = (normal + u * 0.3 - v * 0.6).as_dvec3();
            assert_eq!(face_of_dir(dir), face);
            let uv = sphere_to_face_uv_d(face, spherize_d(dir));
            assert!(
                (uv - DVec2::new(0.65, 0.2)).abs().max_element() < 1e-6,
                "{uv}"
            );
        }
    }
}
