//! Height field of a pool of water: drops disturb it, waves spread and bounce, and the
//! slopes are painted as glints over whatever lies below.

/// Share of its height that a wave keeps after each step.
const DAMPING: f32 = 0.988;

/// Height below which the water counts as still.
const STILL: f32 = 0.03;

/// Opacity of a glint for each unit of slope.
const GLINT: f32 = 0.28;

/// Opacity of the brightest glint.
const BRIGHTEST: f32 = 0.6;

/// A rectangle of cells.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Block {
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
}

/// The water, as a grid of cells with the height of the surface in each of them.
///
/// The cells around the grid and the outline of the wall never move, so waves bounce
/// off them.
#[derive(Default)]
pub struct Water {
    width: usize,
    height: usize,
    current: Vec<f32>,
    previous: Vec<f32>,
    wall: Block,
}

impl Water {
    /// Columns and rows of the grid.
    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    /// Changes the size of the grid, which calms the water if it differs.
    pub fn resize(&mut self, width: usize, height: usize) {
        if (width, height) != (self.width, self.height) {
            self.width = width;
            self.height = height;
            self.current = vec![0.0; width * height];
            self.previous = vec![0.0; width * height];
        }
    }

    /// Places the wall whose outline reflects the waves on both of its sides.
    pub fn set_wall(&mut self, wall: Block) {
        self.wall = wall;
    }

    /// Flattens the whole surface.
    pub fn calm(&mut self) {
        self.current.fill(0.0);
        self.previous.fill(0.0);
    }

    /// Pushes the surface down around a cell, deepest in the middle.
    pub fn drop_at(&mut self, column: f32, row: f32, radius: f32, force: f32) {
        let columns: std::ops::Range<usize> = inner_range(column, radius, self.width);
        for y in inner_range(row, radius, self.height) {
            for x in columns.clone() {
                let distance: f32 = (x as f32 - column).hypot(y as f32 - row);
                if distance < radius {
                    let dent: f32 = (distance / radius * std::f32::consts::PI).cos() + 1.0;
                    self.current[y * self.width + x] -= force * dent / 2.0;
                }
            }
        }
    }

    /// Advances the waves and returns whether any of them is still visible.
    pub fn step(&mut self) -> bool {
        let mut highest: f32 = 0.0;
        for y in 1..self.height.saturating_sub(1) {
            for x in 1..self.width.saturating_sub(1) {
                let cell: usize = y * self.width + x;
                let around: f32 = self.current[cell - 1]
                    + self.current[cell + 1]
                    + self.current[cell - self.width]
                    + self.current[cell + self.width];
                let next: f32 = (around / 2.0 - self.previous[cell]) * DAMPING;
                self.previous[cell] = next;
                highest = highest.max(next.abs()).max(self.current[cell].abs());
            }
        }
        self.hold_wall();
        std::mem::swap(&mut self.current, &mut self.previous);
        highest > STILL
    }

    /// Paints the glints in one color into `pixels`, four bytes of RGBA for each cell.
    pub fn paint(&self, color: [u8; 3], pixels: &mut [u8]) {
        for (cell, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let opacity: f32 = (self.slope(cell).abs() * GLINT).min(BRIGHTEST);
            pixel[..3].copy_from_slice(&color);
            pixel[3] = (opacity * 255.0) as u8;
        }
    }

    /// How much the surface leans at a cell towards the top left, or nothing at the edges.
    fn slope(&self, cell: usize) -> f32 {
        let (x, y): (usize, usize) = (cell % self.width, cell / self.width);
        if x == 0 || y == 0 || x + 1 >= self.width || y + 1 >= self.height {
            return 0.0;
        }
        self.current[cell - 1] - self.current[cell + 1] + self.current[cell - self.width]
            - self.current[cell + self.width]
    }

    /// Keeps the outline of the wall motionless.
    fn hold_wall(&mut self) {
        let Block {
            left,
            top,
            width,
            height,
        } = self.wall;
        let right: usize = (left + width).min(self.width);
        let bottom: usize = (top + height).min(self.height);
        for y in top..bottom {
            for x in left..right {
                if x == left || y == top || x + 1 == right || y + 1 == bottom {
                    self.previous[y * self.width + x] = 0.0;
                }
            }
        }
    }
}

/// Cells within `radius` of `center` along one side of the grid, leaving out its edges.
fn inner_range(center: f32, radius: f32, length: usize) -> std::ops::Range<usize> {
    let first: usize = (center - radius).floor().max(1.0) as usize;
    let end: usize = (center + radius).ceil().max(0.0) as usize + 1;
    first..end.min(length.saturating_sub(1))
}
