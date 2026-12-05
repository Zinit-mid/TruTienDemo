use super::Size;
use anyhow::{ensure, Context, Result};
use image::RgbaImage;
use serde::Deserialize;

type Point = [u32; 2];

#[derive(Deserialize)]
pub(super) struct Fields {
    vertices: Option<Vec<Point>>,
    #[serde(rename = "verticesUV")]
    vertices_uv: Option<Vec<Point>>,
    triangles: Option<Vec<[usize; 3]>>,
}

pub(super) struct Mesh {
    vertices: Vec<Point>,
    vertices_uv: Vec<Point>,
    triangles: Vec<[usize; 3]>,
}

impl Fields {
    pub(super) fn into_mesh(self, size: Size) -> Result<Option<Mesh>> {
        let (vertices, vertices_uv, triangles) =
            match (self.vertices, self.vertices_uv, self.triangles) {
                (None, None, None) => return Ok(None),
                (Some(vertices), Some(vertices_uv), Some(triangles)) => {
                    (vertices, vertices_uv, triangles)
                }
                _ => anyhow::bail!("Đa giác cần vertices, verticesUV và triangles"),
            };
        ensure!(
            vertices.len() >= 3
                && vertices.len() == vertices_uv.len()
                && !triangles.is_empty()
                && vertices.iter().all(|&[x, y]| x <= size.w && y <= size.h)
                && triangles.iter().flatten().all(|&i| i < vertices.len()),
            "Tọa độ hoặc chỉ số tam giác không hợp lệ"
        );
        Ok(Some(Mesh {
            vertices,
            vertices_uv,
            triangles,
        }))
    }
}

impl Mesh {
    pub(super) fn paint(
        &self,
        atlas: &RgbaImage,
        sheet: &mut RgbaImage,
        [left, top]: Point,
        budget: &mut u64,
        check: impl Fn() -> Result<()>,
    ) -> Result<()> {
        ensure!(
            self.vertices_uv
                .iter()
                .all(|&[x, y]| x <= atlas.width() && y <= atlas.height()),
            "Tọa độ verticesUV nằm ngoài trang atlas"
        );
        for &triangle in &self.triangles {
            check()?;
            let vertices = triangle.map(|i| self.vertices[i]);
            let uv = triangle.map(|i| self.vertices_uv[i]);
            let [a, b, c] = vertices.map(|point| point.map(|v| 2 * i64::from(v)));
            let area = edge(a, b, c);
            let [u, v, w] = uv.map(|point| point.map(i64::from));
            ensure!(area != 0 && edge(u, v, w) != 0, "Tam giác suy biến");
            let columns = bounds(vertices.map(|point| point[0]));
            let rows = bounds(vertices.map(|point| point[1]));
            *budget = budget
                .checked_sub(
                    u64::from(columns.end - columns.start) * u64::from(rows.end - rows.start),
                )
                .context("Diện tích xử lý đa giác vượt giới hạn")?;
            for y in rows {
                check()?;
                for x in columns.clone() {
                    // Match the destination pixel center against triangle edges.
                    let point = [2 * i64::from(x) + 1, 2 * i64::from(y) + 1];
                    let weights = [edge(b, c, point), edge(c, a, point), edge(a, b, point)];
                    if weights.iter().any(|weight| weight * area.signum() < 0) {
                        continue;
                    }
                    let sample = |axis| {
                        (weights[0] * u[axis] + weights[1] * v[axis] + weights[2] * w[axis]) / area
                    };
                    let u = (sample(0) as u32).min(atlas.width() - 1);
                    let v = (sample(1) as u32).min(atlas.height() - 1);
                    sheet.put_pixel(left + x, top + y, *atlas.get_pixel(u, v));
                }
            }
        }
        Ok(())
    }
}

fn edge([ax, ay]: [i64; 2], [bx, by]: [i64; 2], [x, y]: [i64; 2]) -> i64 {
    (bx - ax) * (y - ay) - (by - ay) * (x - ax)
}

fn bounds([a, b, c]: [u32; 3]) -> std::ops::Range<u32> {
    a.min(b).min(c)..a.max(b).max(c)
}
