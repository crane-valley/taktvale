/// Every action always has one input, and no input has two actions. To load a
/// saved table, `bind` each of its `changes` on fresh defaults, in any order.
/// If the defaults are not the same any more, the result is still complete.
#[derive(Clone, Debug, PartialEq)]
pub struct Bindings<T> {
    defaults: Vec<T>,
    inputs: Vec<T>,
}

impl<T: Copy + PartialEq> Bindings<T> {
    /// Panics if two actions have the same input.
    pub fn new(defaults: &[T]) -> Self {
        for (action, input) in defaults.iter().enumerate() {
            let other = defaults[..action].iter().position(|i| i == input);
            assert_eq!(other, None, "action {action} has the input of another one")
        }
        Self {
            defaults: defaults.to_vec(),
            inputs: defaults.to_vec(),
        }
    }
    pub fn input(&self, action: usize) -> T {
        self.inputs[action]
    }
    pub fn action(&self, input: T) -> Option<usize> {
        self.inputs.iter().position(|&i| i == input)
    }
    /// If another action has the input, the two swap. Returns that action.
    pub fn bind(&mut self, action: usize, input: T) -> Option<usize> {
        let other = self.action(input).filter(|&o| o != action);
        let old = std::mem::replace(&mut self.inputs[action], input);
        if let Some(other) = other {
            self.inputs[other] = old
        }
        other
    }
    pub fn changes(&self) -> impl Iterator<Item = (usize, T)> + '_ {
        let pairs = self.inputs.iter().zip(&self.defaults).enumerate();
        pairs.filter_map(|(action, (&input, default))| {
            (input != *default).then_some((action, input))
        })
    }
    pub fn reset(&mut self) {
        self.inputs.clone_from(&self.defaults)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(defaults: &str, saved: &[(usize, char)]) -> Bindings<char> {
        let mut table = Bindings::new(&defaults.chars().collect::<Vec<_>>());
        for &(action, input) in saved {
            table.bind(action, input);
        }
        table
    }
    fn inputs(table: &Bindings<char>) -> String {
        (0..table.inputs.len()).map(|a| table.input(a)).collect()
    }
    fn orders(all: &[(usize, char)]) -> Vec<Vec<(usize, char)>> {
        if all.is_empty() {
            return vec![vec![]];
        }
        let mut found = vec![];
        for first in 0..all.len() {
            let mut rest = all.to_vec();
            let first = rest.remove(first);
            found.extend(orders(&rest).into_iter().map(|mut order| {
                order.insert(0, first);
                order
            }))
        }
        found
    }

    #[test]
    fn an_input_of_another_action_is_swapped() {
        let mut table = load("wasd", &[]);
        assert_eq!(table.bind(0, 'x'), None);
        assert_eq!(table.bind(1, 'x'), Some(0));
        assert_eq!(table.bind(1, 'x'), None);
        assert_eq!(inputs(&table), "axsd");
        assert_eq!(table.action('x'), Some(1));
        assert_eq!(table.action('w'), None);
        assert_eq!(table.changes().collect::<Vec<_>>(), [(0, 'a'), (1, 'x')]);
        table.reset();
        assert_eq!(table, load("wasd", &[]))
    }

    #[test]
    fn saved_changes_give_the_same_table_in_any_order() {
        let swap = [(0, 'a')];
        let three_in_a_ring = [(0, 'a'), (1, 's')];
        let ring_and_new_inputs = [(0, 'a'), (1, 's'), (3, 'x'), (4, 'd'), (2, 'y')];
        for (made, wanted) in [
            (&swap[..], "awsdef"),
            (&three_in_a_ring, "aswdef"),
            (&ring_and_new_inputs, "asyxdf"),
        ] {
            let table = load("wasdef", made);
            assert_eq!(inputs(&table), wanted);
            let saved: Vec<_> = table.changes().collect();
            for order in orders(&saved) {
                assert_eq!(load("wasdef", &order), table, "{order:?}")
            }
        }
    }

    #[test]
    fn a_table_stays_complete_when_the_game_has_changed_since() {
        let saved: Vec<_> = load("wasdef", &[(0, 'a'), (1, 's'), (3, 'x')])
            .changes()
            .collect();
        assert_eq!(saved, [(0, 'a'), (1, 's'), (2, 'w'), (3, 'x')]);
        for defaults in ["wasdef", "qwxase", "xswaqr", "ijklmn", "wasd"] {
            for order in orders(&saved) {
                for dropped in 0..=order.len() {
                    let mut order = order.clone();
                    order.truncate(dropped);
                    let table = load(defaults, &order);
                    let mut all: Vec<_> = inputs(&table).chars().collect();
                    all.sort();
                    all.dedup();
                    assert_eq!(all.len(), defaults.len(), "{defaults} {order:?}");
                    for (action, input) in order {
                        assert_eq!(table.input(action), input, "{defaults}");
                        assert_eq!(table.action(input), Some(action))
                    }
                }
            }
        }
    }

    #[test]
    #[should_panic = "action 2 has the input of another one"]
    fn two_actions_cannot_start_with_one_input() {
        load("waw", &[]);
    }
}
