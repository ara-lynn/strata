//! Bounded subpixel rest detection. The caller owns external dependencies/wake events.
use super::chain::Node;
const WINDOW: u16 = 120;
const POLICY: u8 = 1;
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RestState {
    sleeping: bool,
    quiet: u16,
    reference: Vec<Node>,
    context: [u64; 3],
    last_tick: Option<u64>,
    policy: u8,
    #[serde(skip)]
    before: Vec<Node>,
    #[serde(skip)]
    enabled: bool,
}
fn same(a: &[Node], b: &[Node]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            a.position.map(f32::to_bits) == b.position.map(f32::to_bits)
                && a.previous.map(f32::to_bits) == b.previous.map(f32::to_bits)
        })
}
fn tolerance(nodes: &[Node]) -> [f32; 2] {
    let magnitude = nodes
        .iter()
        .flat_map(|n| n.position)
        .map(f32::abs)
        .fold(1.0, f32::max);
    let ulp = f32::from_bits(magnitude.to_bits() + 1) - magnitude;
    [
        (ulp * 2.0).clamp(1.0 / 4096.0, 1.0 / 256.0),
        (ulp * 4.0).clamp(1.0 / 1024.0, 1.0 / 128.0),
    ]
}
impl RestState {
    pub fn idle(&self) -> bool {
        self.quiet == 0 && !self.sleeping
    }
    pub fn sleeping(&self) -> bool {
        self.sleeping
    }
    pub fn tracking(&self) -> bool {
        self.quiet > 0 || self.sleeping
    }
    pub fn wake(&mut self) {
        self.sleeping = false;
        self.quiet = 0;
        self.reference.clear();
        self.enabled = false;
    }
    pub fn valid(&self, nodes: &[Node]) -> bool {
        self.quiet <= WINDOW
            && (!self.tracking()
                || (self.policy == POLICY
                    && self.reference.len() == nodes.len()
                    && self.reference.iter().all(Node::valid)))
    }
    /// An unchanged saved context may continue its quiet window after load.
    pub fn begin(&mut self, nodes: &[Node], tick: u64, context: [u64; 3], eligible: bool) -> bool {
        if !eligible
            || self.context != context
            || self.last_tick != tick.checked_sub(1)
            || self.policy != POLICY
            || (self.sleeping && !same(nodes, &self.reference))
        {
            self.wake();
        }
        self.last_tick = Some(tick);
        self.context = context;
        self.policy = POLICY;
        self.enabled = eligible;
        if self.sleeping {
            return true;
        }
        if eligible {
            self.before.clear();
            self.before.extend_from_slice(nodes);
        }
        false
    }
    /// Returns true when a new stable pose should acquire dependency stamps.
    pub fn observe(&mut self, nodes: &[Node], stable_solver: bool) -> bool {
        if !self.enabled || !stable_solver || self.before.len() != nodes.len() {
            self.wake();
            return false;
        }
        let began = self.quiet == 0;
        if same(nodes, &self.before) {
            self.sleeping = true;
            self.quiet = WINDOW;
            self.reference.clear();
            self.reference.extend_from_slice(nodes);
            return true;
        }
        let [step, drift] = tolerance(nodes);
        let quiet = nodes.iter().zip(&self.before).all(|(a, b)| {
            (a.position[0] - b.position[0]).hypot(a.position[1] - b.position[1]) <= step
                && (a.position[0] - a.previous[0]).hypot(a.position[1] - a.previous[1]) <= step
        });
        if !quiet {
            self.wake();
            return false;
        }
        if began {
            self.reference.clear();
            self.reference.extend_from_slice(nodes);
        }
        if nodes.iter().zip(&self.reference).any(|(a, b)| {
            (a.position[0] - b.position[0]).hypot(a.position[1] - b.position[1]) > drift
        }) {
            self.wake();
            return false;
        }
        self.quiet += 1;
        if self.quiet >= WINDOW {
            self.sleeping = true;
            self.reference.clear();
            self.reference.extend_from_slice(nodes);
        }
        began || self.sleeping
    }
}
