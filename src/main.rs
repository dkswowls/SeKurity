mod tfhe_astar;
mod plain_astar;

use tfhe::prelude::*; 
use tfhe::{generate_keys, ConfigBuilder, set_server_key, FheInt8, FheInt32};
use std::time::Instant;
use std::collections::HashSet;

fn main() {
    // 공통 입력 데이터 정의 (3x3 슬라이딩 퍼즐 상태 배열)
    let start_point: Vec<i8> = vec![4, 1, 3, 0, 2, 5, 6, 7, 8]; // 정상실행 O.
    // let start_point: Vec<i8> = vec![2, 4, 3, 7, 0, 5, 1, 6, 8]; // 정상실행 X.
    // let start_point: Vec<i8> = vec![1, 2, 3, 0, 4, 5, 6, 7, 8]; // 정상실행 O.
    let desti_point: Vec<i8> = vec![1, 2, 3, 4, 0, 5, 6, 7, 8];

    println!("===================================================");
    println!("🧪 PRIVACY-PRESERVING PATHFINDING BENCHMARK START");
    println!("===================================================\n");

    // -------------------------------------------------- //
    // PART 1: 평문 모드 (Plaintext Mode) 실행
    // -------------------------------------------------- //
    println!("[1/2] Running Plaintext Mode...");
    let plain_start_time = Instant::now();
    
    let mut p_list = plain_astar::List::new();
    let mut p_curr_node = plain_astar::Node::new(start_point.clone(), 0, 1, -1, 0, 1);
    p_curr_node.heuristic(&desti_point);
    p_list.push_open(&p_curr_node);

    let mut p_loop_count = 0;

    while p_curr_node.get_h() != 0 {
        let min_idx = plain_astar::compare_cost(p_list.get_open());
        p_curr_node = p_list.get_from_idx(min_idx);
        p_loop_count += 1;

        let elapsed = plain_start_time.elapsed();
        println!(
            "🔄 [Plain Loop {}] running time: {:.6}s (avg {:.6}s/cycle)", 
            p_loop_count, 
            elapsed.as_secs_f64(),
            elapsed.as_secs_f64() / p_loop_count as f64
        );
        println!("✅ f and h value: {}, {}", p_curr_node.get_f(), p_curr_node.get_h());

        println!("====== 🔓 Plaintext Node State (Server View) ======");
        for (idx, val) in p_curr_node.get_state().iter().enumerate() {
            println!(" [Tile {}] Size: 1 bytes | Body: {:02X}", idx, val);
            if idx % 3 == 2 { println!("--------------------------------------------------"); }
        }
        println!("===================================================\n");

        if p_curr_node.get_h() == 0 { break; }
        p_list.mv_open_to_close(&p_curr_node);
        
        let childnode_set = plain_astar::gamma_operation(&p_curr_node, &p_list, p_list.get_list_size() + 1, &desti_point);
        let mut goal_found = false;
        for childnode in childnode_set { 
            if p_list.get_close().iter().any(|closed_node| closed_node.get_state() == childnode.get_state()) {
                continue;
            }
            p_list.push_open(&childnode); 
            
            // 자식을 넣는 순간 정답(h == 0)이 감지되면 화면 출력을 스킵하기 위해 즉시 마킹
            if childnode.get_h() == 0 {
                p_curr_node = childnode.clone(); // 경로 역추적을 위해 최종 노드 갱신
                goal_found = true;
                break;
            }
        }
        if goal_found { 
            break; 
        }
    }
    let plain_duration = plain_start_time.elapsed();
    
    // 평문 모드 경로 역추적
    let mut p_optimal_path: Vec<plain_astar::Node> = Vec::new();
    let mut p_trace_node = p_curr_node.clone();
    loop {
        p_optimal_path.push(p_trace_node.clone());
        if p_trace_node.current_idx == 1 { break; }
        p_trace_node = p_list.get_from_idx(p_trace_node.parent_idx);
    }
    p_optimal_path.reverse();

    println!("🏁 Plaintext Optimal Path Steps:");
    for (i, node) in p_optimal_path.iter().enumerate() {
        println!("  Step {}, {:?}", i, node.get_state());
    }
    println!("⏱️ running time : {}s\n", plain_duration.as_secs_f64());


    // -------------------------------------------------- //
    // PART 2: 동형암호 모드 (TFHE Mode) 실행
    // -------------------------------------------------- //
    println!("===================================================");
    println!("[2/2] Generating FHE Keys... (This might take a while)");
    let config = ConfigBuilder::default().build();
    let (client_key, server_key) = generate_keys(config);

    // Server Key generate (cpu)
    set_server_key(server_key);

    // Initial value encryption
    let enc_zero = FheInt8::try_encrypt_trivial(0).unwrap();
    let enc_one = FheInt8::try_encrypt_trivial(1).unwrap();
    let enc_spoint = tfhe_astar::enc_vec(&start_point, &client_key);
    let enc_dpoint = tfhe_astar::enc_vec(&desti_point, &client_key);

    println!("Starting TFHE Encrypted Mode...");
    // measument start
    let start_time = Instant::now(); 
    
    let mut list = tfhe_astar::List::new(); 
    let mut curr_node = tfhe_astar::Node::new(enc_spoint, enc_zero.clone(), 1, -1, enc_zero.clone(), enc_one.clone()); 
    curr_node.heuristic(&enc_dpoint);
    list.push_open(&curr_node);

    let terminate = false;
    let mut loop_count = 0; 
    let mut pass_sign = false; 
    let mut clist:HashSet<Vec<i8>> = HashSet::new();

    while !terminate {
        // get minimum cost index
        let enc_min_idx = tfhe_astar::compare_cost(list.get_open());
        
        // ----------------------- //
        // Client helper sector
        // encrypted minimum cost decrypt
        let min_idx: i32 = FheInt32::decrypt(&enc_min_idx, &client_key);
        // ----------------------- //

        // get node of minimum index
        curr_node = list.get_from_idx(min_idx);

        let enc_h = curr_node.get_h();
        let dec_h: i8 = FheInt8::decrypt(&enc_h, &client_key);

        if dec_h == 0 {
            break;
        }
        // ----------------------- //

        // node to close list
        list.mv_open_to_close(&curr_node);

        if !pass_sign {
            // Gamma operation
            let childnode_set = tfhe_astar::gamma_operation(&curr_node, list.get_list_size() + 1, &enc_dpoint);

            for childnode in childnode_set {
                list.push_open(&childnode);
            }

            loop_count += 1;
            if loop_count % 1 == 0 {
                let elapsed = start_time.elapsed();
                println!(
                    "🔄 [Loop {}] running time: {:.2}s (avg {:.4}s/cycle)", 
                    loop_count, 
                    elapsed.as_secs_f64(),
                    elapsed.as_secs_f64() / loop_count as f64
                );

                let f_value: i8 = FheInt8::decrypt(&curr_node.get_f(), &client_key);
                let h_value: i8 = FheInt8::decrypt(&curr_node.get_h(), &client_key);

                println!(
                    "✅ f and h value: {}, {}",
                    f_value,
                    h_value,
                );
                
                println!("====== 🔒 Encrypted Node State (Server View) ======");
                for (idx, fhe_val) in curr_node.get_state().iter().enumerate() {
                    let mut serialized_data = Vec::new();
                    tfhe::safe_serialize(fhe_val, &mut serialized_data, 1_000_000_000).unwrap();
                    
                    print!(" [Tile {}] Size: {} bytes | Body: ", idx, serialized_data.len());
                    for byte in &serialized_data[500..510] { print!("{:02X} ", byte); }
                    println!("...");
                    if idx % 3 == 2 { println!("--------------------------------------------------"); }
                }
                println!("===================================================");
                println!();
            }
        }
    }
    let fhe_duration = start_time.elapsed();

    // 동형암호 모드 경로 역추적 및 복호화
    let mut enc_optimal_path: Vec<tfhe_astar::Node> = Vec::new();
    let steps = false;
    
    let mut curr_trace_node = curr_node.clone();
    
    while !steps {
        enc_optimal_path.push(curr_trace_node.clone());

        if curr_trace_node.current_idx == 1 {
            break;
        }
        
        curr_trace_node = list.get_from_idx(curr_trace_node.parent_idx);
    }
    
    let mut optimal_path: Vec<Vec<i8>> = Vec::new();

    for node in enc_optimal_path {
        optimal_path.push(tfhe_astar::dec_vec(&node.state, &client_key));
    }
    optimal_path.reverse();

    // 최종 복호화된 평문 경로 출력 양식
    println!("🏁 TFHE Decrypted Optimal Path Steps:");
    for (i, state) in optimal_path.iter().enumerate() {
        println!("  Step {}, {:?}", i, state);
    }
    println!("⏱️ running time : {}s\n", fhe_duration.as_secs_f64());

    // -------------------------------------------------- //
    // PART 3: 최종 벤치마크 레포트 출력
    // -------------------------------------------------- //
    println!("===================================================");
    println!("📊 BENCHMARK RESULT SUMMARY");
    println!("===================================================");
    println!("🔓 Plaintext A* Total Time : {:.6}s", plain_duration.as_secs_f64());
    println!("🔒 TFHE-rs A* Total Time   : {:.6}s", fhe_duration.as_secs_f64());
    println!("📈 Performance Gap         : {:.2}x slower in FHE", fhe_duration.as_secs_f64() / plain_duration.as_secs_f64());
    println!("===================================================");
}