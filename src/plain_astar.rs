#[derive(Clone)]
pub struct Node {
    pub state: Vec<i8>,
    pub g: i8,
    pub h: i8,
    pub f: i8,
    pub current_idx: i32,
    pub parent_idx: i32,
}

impl Node {
    pub fn new(state: Vec<i8>, g: i8, current_idx: i32, parent_idx: i32) -> Self {
        Node { state, g, h: 0, f: 0, current_idx, parent_idx }
    }

    pub fn heuristic(&mut self, t: &Vec<i8>) {
        let mut total_h = 0;
        for (current_val, target_val) in self.state.iter().zip(t.iter()) {
            if current_val != target_val { total_h += 1; }
        }
        self.h = total_h;
        self.f = self.g + self.h;
    }

    pub fn get_state(&self) -> Vec<i8> { self.state.clone() }
    pub fn get_f(&self) -> i8 { self.f }
    pub fn get_h(&self) -> i8 { self.h }
}

pub struct List {
    pub open: Vec<Node>,
    pub open_idx: Vec<i32>,
    pub close: Vec<Node>,
    pub close_idx: Vec<i32>,
}

impl List {
    pub fn new() -> Self {
        List { open: Vec::new(), open_idx: Vec::new(), close: Vec::new(), close_idx: Vec::new() }
    }

    pub fn push_open(&mut self, node: &Node) {
        self.open_idx.push(node.current_idx);
        self.open.push(node.clone());
    }

    pub fn get_list_size(&self) -> i32 { (self.open_idx.len() + self.close_idx.len()) as i32 }
    pub fn get_open(&self) -> &Vec<Node> { &self.open }

    pub fn get_from_idx(&self, index: i32) -> Node {
        if let Some(node) = self.open.iter().find(|n| n.current_idx == index) { return node.clone(); }
        if let Some(node) = self.close.iter().find(|n| n.current_idx == index) { return node.clone(); }
        panic!("Critical Error: Node index {} not found!", index);
    }

    pub fn mv_open_to_close(&mut self, node: &Node) {
        if let Some(index) = self.open_idx.iter().position(|&idx| idx == node.current_idx) {
            self.open.swap_remove(index);
            self.open_idx.swap_remove(index);
            self.push_close(node);
        }
    }

    pub fn push_close(&mut self, node: &Node) {
        self.close_idx.push(node.current_idx);
        self.close.push(node.clone());
    }

    pub fn get_close(&self) -> Vec<Node> { self.close.clone() }

    pub fn is_duplicated(&self, state: &Vec<i8>) -> bool {
        if self.open.iter().any(|n| &n.state == state) { return true; }
        if self.close.iter().any(|n| &n.state == state) { return true; }
        false
    }
}

pub fn compare_cost(node_set: &Vec<Node>) -> i32 {
    let mut min_f = node_set[0].get_f();
    let mut min_idx = node_set[0].current_idx;
    for node in node_set.iter().skip(1) {
        if node.get_f() < min_f {
            min_f = node.get_f();
            min_idx = node.current_idx;
        }
    }
    min_idx
}

pub fn gamma_operation(parent: &Node, list: &List, next_idx_start: i32, desti: &Vec<i8>) -> Vec<Node> {
    let mut children: Vec<Node> = Vec::new();
    let mut current_idx_counter = next_idx_start;
    let directions = [(-3, "Up"), (3, "Down"), (-1, "Left"), (1, "Right")];

    for (offset, _) in directions.iter() {
        let mut new_state = parent.state.clone();
        let mut valid = false;

        if let Some(zero_pos) = parent.state.iter().position(|&x| x == 0) {
            let target = zero_pos as i8 + offset;
            if target >= 0 && target < 9 {
                let target = target as usize;
                if !(*offset == 1 && (zero_pos % 3 == 2)) && !(*offset == -1 && (zero_pos % 3 == 0)) {
                    new_state.swap(zero_pos, target);
                    if !list.is_duplicated(&new_state) { valid = true; }
                }
            }
        }

        if valid {
            let new_g = parent.g + 1;
            let mut child_node = Node::new(new_state, new_g, current_idx_counter, parent.current_idx);
            child_node.heuristic(desti);
            children.push(child_node);
            current_idx_counter += 1;
        }
    }
    children
}

// Plaintext 탐색 수행 및 (경로, 소요시간) 반환 함수
pub fn run_plain_astar(start_point: &Vec<i8>, desti_point: &Vec<i8>) -> (Vec<Vec<i8>>, f64) {
    let start_time = std::time::Instant::now();
    let mut p_list = List::new();
    let mut p_curr_node = Node::new(start_point.clone(), 0, 1, -1);
    p_curr_node.heuristic(desti_point);
    p_list.push_open(&p_curr_node);

    while p_curr_node.get_h() != 0 {
        let min_idx = compare_cost(p_list.get_open());
        p_curr_node = p_list.get_from_idx(min_idx);

        if p_curr_node.get_h() == 0 { break; }
        p_list.mv_open_to_close(&p_curr_node);

        let childnode_set = gamma_operation(&p_curr_node, &p_list, p_list.get_list_size() + 1, desti_point);
        let mut goal_found = false;
        for childnode in childnode_set {
            if p_list.get_close().iter().any(|closed_node| closed_node.get_state() == childnode.get_state()) { continue; }
            p_list.push_open(&childnode);
            if childnode.get_h() == 0 {
                p_curr_node = childnode.clone();
                goal_found = true;
                break;
            }
        }
        if goal_found { break; }
    }
    let duration = start_time.elapsed().as_secs_f64();

    // 평문 경로 역추적
    let mut path: Vec<Vec<i8>> = Vec::new();
    let mut trace_node = p_curr_node.clone();
    loop {
        path.push(trace_node.get_state());
        if trace_node.current_idx == 1 { break; }
        trace_node = p_list.get_from_idx(trace_node.parent_idx);
    }
    path.reverse();

    (path, duration)
}