//! Взвешенные фазы операции: монотонный прогресс по весам этапов.

/// Взвешенный прогресс по фазам: монотонно, clamp `0.0..=1.0`,
/// сумма весов нормируется.
#[derive(Debug, Clone)]
pub struct WeightedProgress {
    weights: Vec<u32>,
    total: u32,
    last: f64,
}

impl WeightedProgress {
    pub fn new(weights: &[u32]) -> Self {
        Self {
            weights: weights.to_vec(),
            total: weights.iter().sum(),
            last: 0.0,
        }
    }

    pub fn advance_to(&mut self, phase_index: usize) -> f64 {
        let value = if self.weights.is_empty() {
            1.0
        } else if phase_index >= self.weights.len() {
            1.0
        } else if self.total == 0 {
            ((phase_index + 1) as f64 / self.weights.len() as f64).clamp(0.0, 1.0)
        } else {
            let cum: u32 = self.weights[..=phase_index].iter().sum();
            (cum as f64 / self.total as f64).clamp(0.0, 1.0)
        };
        let value = value.max(self.last);
        self.last = value;
        value
    }
}

