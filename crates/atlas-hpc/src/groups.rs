/// Path-compressed components for algorithms that choose their own surviving root.
/// Stores one word per index. Reset reuses the backing allocation.
#[derive(Default)]
pub struct ComponentRoots {
    parent: Vec<usize>,
}
impl ComponentRoots {
    pub fn reset(&mut self, length: usize) {
        self.parent.clear();
        self.parent.resize(length, usize::MAX);
    }
    pub fn push_active(&mut self) -> usize {
        let index = self.parent.len();
        self.parent.push(index);
        index
    }
    pub fn active(&self, index: usize) -> bool {
        self.parent[index] != usize::MAX
    }
    pub fn is_root(&self, index: usize) -> bool {
        self.parent[index] == index
    }
    pub fn make(&mut self, index: usize) {
        assert!(!self.active(index), "cannot reset a live component");
        self.parent[index] = index;
    }
    pub fn find(&mut self, mut index: usize) -> usize {
        assert!(self.active(index), "inactive component has no root");
        while self.parent[index] != index {
            self.parent[index] = self.parent[self.parent[index]];
            index = self.parent[index];
        }
        index
    }
    /// Both arguments must be active roots as returned by find.
    pub fn link_roots(&mut self, parent: usize, child: usize) {
        assert_eq!(self.parent[parent], parent);
        assert_eq!(self.parent[child], child);
        self.parent[child] = parent;
    }
}

/// Components with sizes and union by size.
pub struct UnionFind {
    roots: ComponentRoots,
    sizes: Vec<usize>,
}
impl UnionFind {
    pub fn new(length: usize) -> Self {
        let mut roots = ComponentRoots::default();
        roots.reset(length);
        Self {
            roots,
            sizes: vec![0; length],
        }
    }
    pub fn active(&self, index: usize) -> bool {
        self.roots.active(index)
    }
    pub fn make(&mut self, index: usize) {
        self.roots.make(index);
        self.sizes[index] = 1;
    }
    pub fn find(&mut self, index: usize) -> usize {
        self.roots.find(index)
    }
    pub fn push_active(&mut self) -> usize {
        self.sizes.push(1);
        self.roots.push_active()
    }
    pub fn size(&mut self, index: usize) -> usize {
        let root = self.find(index);
        self.sizes[root]
    }
    pub fn union(&mut self, a: usize, b: usize) -> usize {
        let (mut a, mut b) = (self.find(a), self.find(b));
        if self.sizes[a] < self.sizes[b] {
            std::mem::swap(&mut a, &mut b);
        }
        self.attach(a, b)
    }
    pub fn attach(&mut self, a: usize, b: usize) -> usize {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.roots.link_roots(a, b);
            self.sizes[a] += self.sizes[b];
        }
        a
    }
}

#[derive(Default)]
pub struct LabelGroups {
    offsets: Vec<usize>,
    members: Vec<usize>,
}
impl LabelGroups {
    pub fn count(&self) -> usize {
        self.offsets.len().saturating_sub(1)
    }
    pub fn members_of(&self, label: usize) -> &[usize] {
        &self.members[self.offsets[label]..self.offsets[label + 1]]
    }
    /// Rebuild contiguous groups in source order. Negative labels are omitted.
    pub fn rebuild(&mut self, labels: &[i32], count: usize) {
        self.offsets.clear();
        self.offsets.resize(count + 1, 0);
        let offsets = &mut self.offsets;
        for &label in labels.iter().filter(|&&label| label >= 0) {
            offsets[label as usize + 1] += 1;
        }
        for label in 0..count {
            offsets[label + 1] += offsets[label];
        }
        self.members.resize(offsets[count], 0);
        // Fill from each group's end. The cursors become its starts.
        for (index, &label) in labels
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, label)| **label >= 0)
        {
            let end = &mut offsets[label as usize + 1];
            *end -= 1;
            self.members[*end] = index;
        }
        offsets.copy_within(1.., 0);
        offsets[count] = self.members.len();
    }
}
pub fn group_by_label(labels: &[i32], count: usize) -> LabelGroups {
    let mut groups = LabelGroups::default();
    groups.rebuild(labels, count);
    groups
}
