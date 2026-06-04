use tfhe::prelude::*;
use tfhe::{ClientKey, FheInt8, FheInt32, FheBool};

#[derive(Clone)]
pub struct Node {
    pub state: Vec<FheInt8>,
    pub g: FheInt8,
    pub h: FheInt8,
    pub f: FheInt8,
    pub current_idx: i32,
    pub parent_idx: i32,
    pub zero: FheInt8,
    pub one: FheInt8,
}

impl Node {
    pub fn new(state: Vec<FheInt8>, g: FheInt8, current_idx: i32, parent_idx: i32, zero: FheInt8, one: FheInt8) -> Self {
        Node {
            state: state,
            g: g,
            h: zero.clone(),
            f: zero.clone(),
            current_idx: current_idx,
            parent_idx: parent_idx,

            zero: zero.clone(),
            one: one,
        }
    }

    pub fn heuristic(&mut self, t: &Vec<FheInt8>) {
        let mut total_h = self.zero.clone();
        for (current_val, target_val) in self.state.iter().zip(t.iter()) {
            let is_correct: FheBool = (current_val - target_val).eq(&self.zero);
            let cost = is_correct.select(&self.zero, &self.one);
            total_h = &total_h + &cost;
        }
        self.h = total_h;
        self.f = &self.g + &self.h;
    }
   
    pub fn get_state(&self) -> Vec<FheInt8> {
        self.state.clone()
    }

    pub fn get_f(&self) -> FheInt8 {
        self.f.clone()
    }

    pub fn get_h(&self) -> FheInt8 {
        self.h.clone()
    }

    pub fn set_parent(&mut self, idx: i32) {
        self.parent_idx = idx;
    }
}

pub struct List {
    pub open: Vec<Node>,
    pub open_idx: Vec<i32>,
    pub close: Vec<Node>,
    pub close_idx: Vec<i32>,
}

impl List {
    pub fn new() -> Self {
        List {
            open: Vec::new(),
            open_idx: Vec::new(),
            close: Vec::new(),
            close_idx: Vec::new(),
        }
    }

    pub fn push_open(&mut self, node: &Node) {
        self.open_idx.push(node.current_idx);
        self.open.push(node.clone());
    }

    pub fn get_list_size(&self) -> i32 {
        (self.open_idx.len() + self.close_idx.len()) as i32
    }

    pub fn get_open(&self) -> &Vec<Node> {
        &self.open
    }

    pub fn get_from_idx(&self, index: i32) -> Node {
        if let Some(node) = self.open.iter().find(|n| n.current_idx == index) {
            return node.clone();
        }
        if let Some(node) = self.close.iter().find(|n| n.current_idx == index) {
            return node.clone();
        }
        panic!("Critical Error: Node index {} not found anywhere!", index);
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

    pub fn get_close(&self) -> Vec<Node> {
        self.close.clone()
    }
}

pub fn enc_vec(x: &Vec<i8>, key: &ClientKey) -> Vec<FheInt8> {
    x.iter().map(|val| FheInt8::encrypt(*val, key)).collect()
}

pub fn dec_vec(enc_x: &Vec<FheInt8>, key: &ClientKey) -> Vec<i8> {
    enc_x.iter().map(|val| FheInt8::decrypt(val, key)).collect()
}

pub fn compare_cost(node_set: &Vec<Node>) -> FheInt32 {
    let mut min_f = node_set[0].get_f();
    let mut min_idx = FheInt32::try_encrypt_trivial(node_set[0].current_idx).unwrap();
    for node in node_set.iter().skip(1) {
        let is_smaller: FheBool = node.get_f().lt(&min_f);
        min_f = is_smaller.select(&node.get_f(), &min_f);
        let curr_idx_enc = FheInt32::try_encrypt_trivial(node.current_idx).unwrap();
        min_idx = is_smaller.select(&curr_idx_enc, &min_idx);
    }
    min_idx
}

pub fn gamma_operation(parent: &Node, next_idx_start: i32, desti: &Vec<FheInt8>) -> Vec<Node> {
    let mut children: Vec<Node> = Vec::new();
    let mut current_idx_counter = next_idx_start;
    
    // four forward define
    // Up(-3), Down(+3), Left(-1), Right(+1)
    let directions = [(-3, "Up"), (3, "Down"), (-1, "Left"), (1, "Right")];
    
    // compare with blank(0)
    let zero_enc = FheInt8::try_encrypt_trivial(0).unwrap();
    // increasement g
    let one_cost = FheInt8::try_encrypt_trivial(1).unwrap();

    for (offset, _) in directions.iter() {
        // 1. parent state clone
        let mut new_state = parent.state.clone();
        // 2. valid swap check 3x3 puzzle based (0~8 인덱스)
        for i in 0..9 {
            let target = i as i8 + offset;
            // out of bound check
            if target < 0 || target >= 9 { continue; }
            // (2) boundary check (protect Left/Right line swap)
            if *offset == 1 && (i % 3 == 2) { continue; } // Right wall
            if *offset == -1 && (i % 3 == 0) { continue; } // Left wall
            
            let target = target as usize;

            // (3) swap logic (Blind Swap)
            let is_zero: FheBool = parent.state[i].eq(&zero_enc);
            
            // if value is 0 swap, else keep (use select)
            let val_i = new_state[i].clone();
            let val_target = new_state[target].clone();

            // i position: if 0 is current, get target, else keep
            new_state[i] = is_zero.select(&val_target, &val_i);
            // target position: if i is 0, bring 0(val_i), else keep
            new_state[target] = is_zero.select(&val_i, &val_target);
        }

        // 3. calculation g(n) : parent g + 1
        let new_g = &parent.g + &one_cost;
        
        let zero = FheInt8::try_encrypt_trivial(0).unwrap();
        let one = FheInt8::try_encrypt_trivial(1).unwrap();

        // 3. calculation g(n) : parent g + 1
        let mut child_node = Node::new(new_state, new_g, current_idx_counter, parent.current_idx, zero, one);
        child_node.heuristic(desti);
        children.push(child_node);
        current_idx_counter += 1;
    }
    children
}