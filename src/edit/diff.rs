//! Line alignment adapted from jsdiff 8.0.4, used by Pi 1.0.
//! Copyright (c) 2009-2015 Kevin Decker. See JSDIFF-LICENSE.
use similar::{DiffOp, DiffTag};
use std::{collections::HashMap, rc::Rc};

struct Component {
    previous: Option<Rc<Self>>,
    tag: DiffTag,
    len: usize,
}

impl Drop for Component {
    fn drop(&mut self) {
        // Free an unshared chain iteratively, even for very large diffs.
        let mut previous = self.previous.take();
        while let Some(mut node) = previous {
            let Some(component) = Rc::get_mut(&mut node) else {
                break;
            };
            previous = component.previous.take();
        }
    }
}

#[derive(Clone, Default)]
struct Path {
    old: usize,
    new: usize,
    end: Option<Rc<Component>>,
}

impl Path {
    fn add(&mut self, tag: DiffTag, len: usize) {
        if len == 0 {
            return;
        }
        let (len, previous) = match self.end.take() {
            Some(end) if end.tag == tag => (len + end.len, end.previous.clone()),
            end => (len, end),
        };
        self.end = Some(Rc::new(Component { previous, tag, len }));
    }

    fn advance_equal(&mut self, old: &[&str], new: &[&str]) {
        let count = old[self.old..]
            .iter()
            .zip(&new[self.new..])
            .take_while(|(a, b)| a == b)
            .count();
        self.old += count;
        self.new += count;
        self.add(DiffTag::Equal, count);
    }

    fn operations(&self) -> Vec<DiffOp> {
        let mut components = Vec::new();
        let mut node = self.end.as_deref();
        while let Some(component) = node {
            components.push(component);
            node = component.previous.as_deref();
        }
        let (mut old_index, mut new_index) = (0, 0);
        let mut result = Vec::with_capacity(components.len());
        for component in components.into_iter().rev() {
            let len = component.len;
            result.push(match component.tag {
                DiffTag::Equal => DiffOp::Equal {
                    old_index,
                    new_index,
                    len,
                },
                DiffTag::Insert => DiffOp::Insert {
                    old_index,
                    new_index,
                    new_len: len,
                },
                DiffTag::Delete => DiffOp::Delete {
                    old_index,
                    new_index,
                    old_len: len,
                },
                DiffTag::Replace => unreachable!("replacement consists of elementary steps"),
            });
            if component.tag != DiffTag::Insert {
                old_index += len;
            }
            if component.tag != DiffTag::Delete {
                new_index += len;
            }
        }
        result
    }
}

pub(super) fn line_operations(old: &[&str], new: &[&str]) -> Vec<DiffOp> {
    let mut initial = Path::default();
    initial.advance_equal(old, new);
    if initial.old == old.len() && initial.new == new.len() {
        return initial.operations();
    }
    let mut paths = HashMap::from([(0, initial)]);
    let mut min_diagonal = -(new.len() as isize);
    let mut max_diagonal = old.len() as isize;
    for edits in 1..=(old.len() + new.len()) as isize {
        let first = min_diagonal.max(-edits);
        let first = first + (edits - first).rem_euclid(2);
        for diagonal in (first..=max_diagonal.min(edits)).step_by(2) {
            let delete = paths
                .remove(&(diagonal - 1))
                .filter(|path| path.old < old.len());
            let insert = paths
                .get(&(diagonal + 1))
                .filter(|path| path.new < new.len());
            let mut path = match (delete, insert) {
                (Some(mut removed), added)
                    if added.is_none_or(|added| removed.old >= added.old) =>
                {
                    removed.old += 1;
                    removed.add(DiffTag::Delete, 1);
                    removed
                }
                (_, Some(added)) => {
                    let mut added = added.clone();
                    added.new += 1;
                    added.add(DiffTag::Insert, 1);
                    added
                }
                _ => {
                    paths.remove(&diagonal);
                    continue;
                }
            };
            path.advance_equal(old, new);
            if path.old == old.len() && path.new == new.len() {
                return path.operations();
            }
            if path.old == old.len() {
                max_diagonal = max_diagonal.min(diagonal - 1);
            }
            if path.new == new.len() {
                min_diagonal = min_diagonal.max(diagonal + 1);
            }
            paths.insert(diagonal, path);
        }
    }
    unreachable!("a complete edit path always exists")
}
