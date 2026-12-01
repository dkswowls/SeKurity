use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};
use rayon::prelude::*;
use tfhe::set_server_key;

use tfhe_astar_test::protocol::*;
use tfhe_astar_test::tfhe_astar::*;

fn main() {
    let listener = TcpListener::bind("0.0.0.0:8080").unwrap();
    println!("🖥️ Server listening on port 8080...");

    let (mut stream, addr) = listener.accept().unwrap();
    println!("✅ Client connected from: {}", addr);

    let init_data: InitPacket = recv_msg(&mut stream);
    let gpu_key = init_data.compressed_server_key.decompress_to_gpu();
    
    SERVER_KEY.get_or_init(|| Arc::new(gpu_key.clone()));
    set_server_key(gpu_key);

    (0..rayon::current_num_threads()).into_par_iter().for_each(|_| {
        ensure_server_key();
    });

    init_constants(init_data.enc_zero, init_data.enc_one);
    let enc_spoint = init_data.enc_spoint;
    let enc_dpoint = init_data.enc_dpoint;

    let total_start_time = Instant::now();

    let mut list = List::new();
    let zero = constants().0.clone();
    let mut curr = Node {
        state: enc_spoint,
        g: zero.clone(),
        h: zero.clone(),
        f: zero.clone(),
        current_idx: 0,
        parent_idx: -1,
        enc_idx: None,
    };
    curr.heuristic(&enc_dpoint);
    list.add_open(curr);

    let terminate = false;
    let mut loop_count = 0;
    let mut goal_idx: i32 = 0;

    let mut time_compare_cost = Duration::ZERO;
    let mut time_compare_is = Duration::ZERO;
    let mut time_gamma_op = Duration::ZERO;
    let mut time_network_helper = Duration::ZERO;

    while !terminate {
        let t_start = Instant::now();
        let enc_min_idx = compare_cost(list.pool(), list.open_indices());
        time_compare_cost += t_start.elapsed();

        let t_net1 = Instant::now();
        send_msg(&mut stream, &enc_min_idx);
        let min_idx: i32 = recv_msg(&mut stream);
        time_network_helper += t_net1.elapsed();

        goal_idx = min_idx;

        let t_is = Instant::now();
        let is_enc = compare_is(list.pool(), list.close_indices(), list.get(min_idx));
        time_compare_is += t_is.elapsed();

        let t_net2 = Instant::now();
        let enc_h = list.get(min_idx).h.clone();
        send_msg(&mut stream, &CheckReq { is_enc, enc_h });
        let resp: CheckResp = recv_msg(&mut stream);
        time_network_helper += t_net2.elapsed();

        if resp.dec_h == 0 {
            break;
        }

        if !resp.pass_sign {
            let curr_node = list.get(min_idx).clone();
            list.mv_open_to_close(min_idx);

            let t_gamma = Instant::now();
            let childnode_set = gamma_operation(&curr_node, &enc_dpoint);
            time_gamma_op += t_gamma.elapsed();

            for childnode in childnode_set {
                list.add_open(childnode);
            }

            loop_count += 1;
            let total_fhe_time = time_compare_cost + time_compare_is + time_gamma_op;
            let total_elapsed = total_start_time.elapsed();

            println!(
                "🔄 [Loop {}] running time: {:.2}s (avg {:.4}s/cycle) | Pure FHE: {:.2}s (avg {:.4}s/cycle)",
                loop_count,
                total_elapsed.as_secs_f64(),
                total_elapsed.as_secs_f64() / loop_count as f64,
                total_fhe_time.as_secs_f64(),
                total_fhe_time.as_secs_f64() / loop_count as f64
            );
            print_encrypted_node_state(list.get(min_idx));
        } else {
            list.rm_in_open(min_idx);
        }
    }

    println!("\n🎯 Target reached! Constructing encrypted optimal path...");

    let mut raw_path: Vec<Vec<tfhe::FheInt8>> = Vec::new();
    let mut idx = goal_idx;
    loop {
        let node = list.get(idx);
        raw_path.push(node.state.clone());
        if idx == 0 || node.parent_idx == -1 {
            break;
        }
        idx = node.parent_idx;
    }

    send_msg(&mut stream, &raw_path);
    println!("Path solution sent to client\n");

    let total_time_sec = total_start_time.elapsed().as_secs_f64();
    let pure_fhe_sec = (time_compare_cost + time_compare_is + time_gamma_op).as_secs_f64();
    let comp_cost_sec = time_compare_cost.as_secs_f64();
    let comp_is_sec = time_compare_is.as_secs_f64();
    let gamma_sec = time_gamma_op.as_secs_f64();
    let net_sec = time_network_helper.as_secs_f64();

    println!("===================================================");
    println!("📊 SERVER GPU PROFILING & BENCHMARK REPORT");
    println!("===================================================");
    println!("⏱ Total Server Execution Time  : {:.6}s", total_time_sec);
    println!("🔥 Total Pure FHE Compute Time : {:.6}s ({:.1}%)", pure_fhe_sec, (pure_fhe_sec / total_time_sec) * 100.0);
    println!("   ├── compare_cost Time      : {:.6}s ({:.1}%)", comp_cost_sec, (comp_cost_sec / pure_fhe_sec) * 100.0);
    println!("   ├── compare_is Time        : {:.6}s ({:.1}%)", comp_is_sec, (comp_is_sec / pure_fhe_sec) * 100.0);
    println!("   └── gamma_operation Time   : {:.6}s ({:.1}%)", gamma_sec, (gamma_sec / pure_fhe_sec) * 100.0);
    println!("🌐 Network & Helper Latency   : {:.6}s ({:.1}%)", net_sec, (net_sec / total_time_sec) * 100.0);
    println!("===================================================\n");
}