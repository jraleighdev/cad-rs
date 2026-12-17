/// A triangle mesh in GPU-ready form. Pure data: no OCCT, no wgpu types.
#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

impl Mesh {
    /// Axis-aligned bounds as (min corner, max corner).
    /// Empty mesh: origin for both corners.
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for p in &self.positions {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        if self.positions.is_empty() {
            return ([0.0; 3], [0.0; 3]);
        }
        (min, max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_of_triangle() {
        let m = Mesh {
            positions: vec![[0.0, 1.0, 2.0], [3.0, -1.0, 5.0], [2.0, 2.0, 1.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            indices: vec![0, 1, 2],
        };
        assert_eq!(m.bounds(), ([0.0, -1.0, 1.0], [3.0, 2.0, 5.0]));
    }

    #[test]
    fn bounds_of_empty() {
        assert_eq!(Mesh::default().bounds(), ([0.0; 3], [0.0; 3]));
    }
}
