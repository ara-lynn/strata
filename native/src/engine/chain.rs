//! Point-chain integration/constraints and exact spatial forcing cache. No game IDs.
use super::{fields::ForceSources, flows::FlowSample, material::MaterialProfile};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Node {
    pub position: [f32; 2],
    pub(crate) previous: [f32; 2],
}
impl Node {
    pub fn at(position: [f32; 2]) -> Self {
        Self {
            position,
            previous: position,
        }
    }
    pub fn velocity(&self, dt: f32) -> [f32; 2] {
        if !dt.is_finite() || dt <= 0.0 {
            return [0.0; 2];
        }
        std::array::from_fn(|a| (self.position[a] - self.previous[a]) / dt)
    }
    /// Base displacement/damping belong to the caller's existing balance.
    /// The unforced arithmetic/order remains exact, without a velocity round trip.
    pub fn predict(
        &mut self,
        base: [f32; 2],
        damping: f32,
        dt: f32,
        limit: f32,
        forcing: Option<NodeForcing>,
    ) {
        if !dt.is_finite() || dt <= 0.0 || !limit.is_finite() || limit <= 0.0 {
            return;
        }
        let old = self.position;
        let d = std::array::from_fn::<_, 2, _>(|a| (old[a] - self.previous[a]) * damping);
        self.position = std::array::from_fn(|a| old[a] + d[a] + base[a]);
        if let Some(f) = forcing
            && f.active()
        {
            let v = std::array::from_fn::<_, 2, _>(|a| (d[a] + base[a]) / dt);
            let driven =
                std::array::from_fn(|a| (v[a] + f.acceleration[a] * dt).clamp(-limit, limit));
            let dv = f.flow.delta_velocity(driven, f.drag * dt);
            for a in 0..2 {
                self.position[a] += ((driven[a] + dv[a]).clamp(-limit, limit) - v[a]) * dt;
            }
        }
        self.previous = old;
    }
    pub fn valid(&self) -> bool {
        self.position
            .into_iter()
            .chain(self.previous)
            .all(|v| v.is_finite() && v.abs() <= 1e6)
    }
    /// Inelastic point contact: remove normal motion, keep tangential sliding.
    pub fn sweep_slide(
        &mut self,
        origin: [f32; 2],
        skin: f32,
        mut solid: impl FnMut([i32; 2]) -> bool,
    ) {
        let mut from = origin;
        for _ in 0..2 {
            let Some(hit) = super::grid_traversal::trace(from, self.position, &mut solid) else {
                return;
            };
            if hit.normal == [0.0; 2] {
                self.position = origin;
                self.previous = origin;
                return;
            }
            let contact = std::array::from_fn(|a| hit.point[a] + hit.normal[a] * skin);
            if solid(contact.map(|v| v.floor() as i32)) {
                self.position = origin;
                self.previous = origin;
                return;
            }
            for (a, &normal) in hit.normal.iter().enumerate() {
                if normal != 0.0 {
                    self.position[a] = contact[a];
                    self.previous[a] = contact[a];
                }
            }
            from = contact;
        }
        if super::grid_traversal::trace(from, self.position, &mut solid).is_some() {
            self.position = from;
            self.previous = from;
        }
    }
}
#[derive(Clone, Copy, Default)]
pub struct NodeForcing {
    pub acceleration: [f32; 2],
    pub flow: FlowSample,
    pub drag: f32,
}
impl NodeForcing {
    pub fn active(self) -> bool {
        self.acceleration != [0.0; 2] || (self.flow.coverage > 0.0 && self.drag > 0.0)
    }
}
#[derive(Clone, Copy, Default)]
struct Sample {
    valid: bool,
    point: [f32; 2],
    forcing: NodeForcing,
}
#[derive(Clone, Copy, PartialEq)]
struct Key {
    fields_registry: usize,
    flows_registry: usize,
    fields: u64,
    flows: u64,
    magnetic: f32,
    drag: f32,
    active: [bool; 2],
}
#[derive(Clone, Default)]
pub struct ForceSamples {
    samples: Vec<Sample>,
    key: Option<Key>,
    pub field_queries: u64,
    pub flow_queries: u64,
}
impl ForceSamples {
    /// Conservative node extent; no sample allocation for an inactive region.
    pub fn prepare(
        &mut self,
        sources: ForceSources<'_>,
        profile: MaterialProfile,
        nodes: &[Node],
    ) -> bool {
        let field = sources.fields.may_affect(profile.field_response);
        let flow = profile.flow_response.linear_drag > 0.0 && !sources.flows.is_empty();
        let Some(first) = nodes.first() else {
            self.key = None;
            return false;
        };
        if !field && !flow {
            self.key = None;
            return false;
        }
        let center = first.position;
        let radius = nodes
            .iter()
            .map(|n| (n.position[0] - center[0]).hypot(n.position[1] - center[1]))
            .fold(0.0, f32::max);
        let active = [
            field
                && sources
                    .fields
                    .intersects_circle(center, radius, profile.field_response, None),
            flow && sources.flows.intersects_circle(center, radius, None),
        ];
        if !active[0] && !active[1] {
            self.key = None;
            return false;
        }
        let key = Key {
            fields_registry: std::ptr::from_ref(sources.fields) as usize,
            flows_registry: std::ptr::from_ref(sources.flows) as usize,
            fields: sources.fields.revision(),
            flows: sources.flows.revision(),
            magnetic: profile.field_response.magnetic,
            drag: profile.flow_response.linear_drag,
            active,
        };
        self.samples.resize(nodes.len(), Sample::default());
        if self.key != Some(key) {
            self.samples.fill(Sample::default());
            self.key = Some(key);
        }
        true
    }
    pub fn sample(
        &mut self,
        index: usize,
        point: [f32; 2],
        sources: ForceSources<'_>,
    ) -> NodeForcing {
        let key = self.key.expect("prepare active chain forcing");
        let s = &mut self.samples[index];
        if !s.valid || s.point != point {
            let mut f = NodeForcing {
                drag: key.drag,
                ..Default::default()
            };
            if key.active[0] {
                f.acceleration = sources.fields.acceleration(
                    point,
                    super::material::FieldResponse {
                        magnetic: key.magnetic,
                    },
                    None,
                );
                self.field_queries = self.field_queries.wrapping_add(1);
            }
            if key.active[1] {
                f.flow = sources.flows.sample(point, None);
                self.flow_queries = self.flow_queries.wrapping_add(1);
            }
            *s = Sample {
                valid: true,
                point,
                forcing: f,
            };
        }
        s.forcing
    }
    pub fn sampled_position(&self, index: usize) -> [f32; 2] {
        self.samples[index].point
    }
    pub fn forced(&self, index: usize) -> bool {
        self.samples[index].valid && self.samples[index].forcing.active()
    }
}
/// Sequential distance projection, preserving the legacy solver's ordering.
pub fn constrain(nodes: &mut [Node], anchor: Option<[f32; 2]>, rest: f32, iterations: usize) {
    if nodes.is_empty() {
        return;
    }
    for _ in 0..iterations {
        if let Some(root) = anchor {
            nodes[0].position = root;
        }
        for i in 1..nodes.len() {
            let a = nodes[i - 1].position;
            let b = nodes[i].position;
            let d = [b[0] - a[0], b[1] - a[1]];
            let length = d[0].hypot(d[1]).max(0.001);
            let error = (length - rest) / length;
            let weight = if i == 1 && anchor.is_some() { 1.0 } else { 0.5 };
            nodes[i].position[0] -= d[0] * error * weight;
            nodes[i].position[1] -= d[1] * error * weight;
            if i > 1 || anchor.is_none() {
                nodes[i - 1].position[0] += d[0] * error * 0.5;
                nodes[i - 1].position[1] += d[1] * error * 0.5;
            }
        }
    }
}

/// Spend extra bounded work only when the predicted link strain requires it.
pub fn constrain_bounded(
    nodes: &mut [Node],
    anchor: Option<[f32; 2]>,
    rest: f32,
    min: usize,
    max: usize,
    tolerance: f32,
) -> usize {
    let mut count = min.min(max);
    constrain(nodes, anchor, rest, count);
    let low = (rest * (1.0 - tolerance)).max(0.0).powi(2);
    let high = (rest * (1.0 + tolerance)).powi(2);
    while count < max
        && nodes.windows(2).any(|p| {
            let d = [
                p[1].position[0] - p[0].position[0],
                p[1].position[1] - p[0].position[1],
            ];
            let square = d[0] * d[0] + d[1] * d[1];
            square < low || square > high
        })
    {
        let batch = (max - count).min(4);
        constrain(nodes, anchor, rest, batch);
        count += batch;
    }
    count
}
