use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::sync::{Arc, OnceLock};
use tfhe::prelude::*;
use tfhe::{ClientKey, set_server_key, CudaServerKey, FheBool, FheInt32, FheInt8};

// ---------------------------------------------------------------------------
// Shared trivially-encrypted constants (0 and 1)
// ---------------------------------------------------------------------------
static CONSTS: OnceLock<(FheInt8, FheInt8)> = OnceLock::new();

pub fn init_constants(zero: FheInt8, one: FheInt8) {
    let _ = CONSTS.set((zero, one));
}

pub fn constants() -> &'static (FheInt8, FheInt8) {
    CONSTS
        .get()
        .expect("constants not initialized (client InitPacket required)")
}

// ---------------------------------------------------------------------------
// GPU Server Key & Thread-local initialization for Rayon
// ---------------------------------------------------------------------------
pub static SERVER_KEY: OnceLock<Arc<CudaServerKey>> = OnceLock::new();

thread_local! {
    static KEY_READY: Cell<bool> = const { Cell::new(false) };
}

pub fn ensure_server_key() {
    KEY_READY.with(|ready| {
        if !ready.get() {
            let arc = SERVER_KEY
                .get()
                .expect("SERVER_KEY must be set before parallel TFHE operations")
                .clone();
            let key: CudaServerKey = (*arc).clone();
            set_server_key(key);
            ready.set(true);
        }
    });
}

// ---------------------------------------------------------------------------
// Node & List structure
// ---------------------------------------------------------------------------
#[derive(Clone, Serialize, Deserialize)]
pub struct Node {
    pub state: Vec<FheInt8>,
    pub g: FheInt8,
    pub h: FheInt8,
    pub f: FheInt8,
    pub current_idx: i32,
    pub parent_idx: i32,
    pub enc_idx: Option<FheInt32>,
}

impl Node {
    pub fn heuristic(&mut self, t: &[FheInt8]) {
        let (zero, one) = constants();
        let mut total_h = zero.clone();

        for (current_val, target_val) in self.state.iter().zip(t.iter()) {
            let is_correct: FheBool = current_val.eq(target_val);
            let cost = is_correct.select(zero, one);
            total_h = &total_h + &cost;
        }

        self.h = total_h;
        self.f = &self.g + &self.h;
    }
}

pub struct List {
    pool: Vec<Node>,
    open: Vec<i32>,
    close: Vec<i32>,
}

impl Default for List {
    fn default() -> Self {
        Self::new()
    }
}

impl List {
    pub fn new() -> Self {
        List {
            pool: Vec::new(),
            open: Vec::new(),
            close: Vec::new(),
        }
    }

    pub fn add_open(&mut self, node: Node) -> i32 {
        ensure_server_key();
        let idx = self.pool.len() as i32;
        let node = Node {
            current_idx: idx,
            enc_idx: Some(FheInt32::try_encrypt_trivial(idx).unwrap()),
            ..node
        };
        self.pool.push(node);
        self.open.push(idx);
        idx
    }

    pub fn open_indices(&self) -> &[i32] {
        &self.open
    }

    pub fn close_indices(&self) -> &[i32] {
        &self.close
    }

    pub fn pool(&self) -> &[Node] {
        &self.pool
    }

    pub fn get(&self, idx: i32) -> &Node {
        &self.pool[idx as usize]
    }

    pub fn mv_open_to_close(&mut self, idx: i32) {
        if let Some(pos) = self.open.iter().position(|&x| x == idx) {
            self.open.swap_remove(pos);
            self.close.push(idx);
        }
    }

    pub fn rm_in_open(&mut self, idx: i32) {
        if let Some(pos) = self.open.iter().position(|&x| x == idx) {
            self.open.swap_remove(pos);
        }
    }
}

pub fn enc_vec(x: &[i8], key: &ClientKey) -> Vec<FheInt8> {
    x.iter().map(|val| FheInt8::encrypt(*val, key)).collect()
}

pub fn dec_vec(enc_x: &[FheInt8], key: &ClientKey) -> Vec<i8> {
    enc_x.iter().map(|val| FheInt8::decrypt(val, key)).collect()
}

// ---------------------------------------------------------------------------
// Core A* Operations (Parallelized with Rayon)
// ---------------------------------------------------------------------------
pub fn compare_cost(pool: &[Node], indices: &[i32]) -> FheInt32 {
    assert!(!indices.is_empty(), "open list is empty; no path found");

    let first = indices[0] as usize;
    let identity = (pool[first].f.clone(), pool[first].enc_idx.clone().unwrap());
    let (_, min_idx) = indices
        .par_iter()
        .map(|&i| {
            ensure_server_key();
            let node = &pool[i as usize];
            (node.f.clone(), node.enc_idx.clone().unwrap())
        })
        .reduce(
            move || identity.clone(),
            |(a_f, a_idx), (b_f, b_idx)| {
                ensure_server_key();
                let b_smaller = b_f.lt(&a_f);
                let f = b_smaller.select(&b_f, &a_f);
                let idx = b_smaller.select(&b_idx, &a_idx);
                (f, idx)
            },
        );

    min_idx
}

pub fn compare_is(pool: &[Node], indices: &[i32], operand: &Node) -> FheBool {
    if indices.is_empty() {
        return FheBool::try_encrypt_trivial(false).unwrap();
    }

    let operand_state = &operand.state;

    indices
        .par_iter()
        .map(|&i| {
            ensure_server_key();
            let node = &pool[i as usize];
            node.state
                .iter()
                .zip(operand_state.iter())
                .map(|(a, b)| a.eq(b))
                .reduce(|acc, e| &acc & &e)
                .unwrap()
        })
        .reduce(
            || FheBool::try_encrypt_trivial(false).unwrap(),
            |a, b| &a | &b,
        )
}

pub fn gamma_operation(parent: &Node, desti: &[FheInt8]) -> Vec<Node> {
    let directions: [i8; 4] = [-3, 3, -1, 1]; // Up, Down, Left, Right

    directions
        .par_iter()
        .map(|&offset| {
            ensure_server_key();
            let (zero, one) = constants();
            let mut new_state = parent.state.clone();

            for i in 0..9 {
                let target = i as i8 + offset;

                if target < 0 || target >= 9 {
                    continue;
                }
                if offset == 1 && (i % 3 == 2) {
                    continue;
                }
                if offset == -1 && (i % 3 == 0) {
                    continue;
                }

                let target = target as usize;
                let is_zero: FheBool = parent.state[i].eq(zero);
                let val_i = new_state[i].clone();
                let val_target = new_state[target].clone();

                new_state[i] = is_zero.select(&val_target, &val_i);
                new_state[target] = is_zero.select(&val_i, &val_target);
            }

            let new_g = &parent.g + one;

            let mut child = Node {
                state: new_state,
                g: new_g,
                h: zero.clone(),
                f: zero.clone(),
                current_idx: 0,
                parent_idx: parent.current_idx,
                enc_idx: None,
            };

            child.heuristic(desti);
            child
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Print Encrypted Node State (Logging Utility)
// ---------------------------------------------------------------------------
pub fn print_encrypted_node_state(node: &Node) {
    println!("====== 🔒 Encrypted Node State (Server View) ======");
    for (idx, fhe_val) in node.state.iter().enumerate() {
        let serialized_data = bincode::serialize(fhe_val).unwrap();

        print!(" [Tile {}] Size: {} bytes | Body: ", idx, serialized_data.len());
        let end_idx = 510.min(serialized_data.len());
        let start_idx = 500.min(end_idx);

        for byte in &serialized_data[start_idx..end_idx] {
            print!("{:02X} ", byte);
        }
        println!("...");

        if idx % 3 == 2 {
            println!("--------------------------------------------------");
        }
    }
    println!("===================================================\n");
}