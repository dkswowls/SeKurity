use std::net::TcpStream;
use std::time::Instant;
use tfhe::prelude::*;
use tfhe::{set_server_key, ClientKey, CompressedServerKey, ConfigBuilder, FheBool, FheInt32, FheInt8};

// 라이브러리 모듈 가져오기
use tfhe_astar_test::protocol::*;
use tfhe_astar_test::tfhe_astar::*;

fn main() {
    println!("--------------------------------------------------");
    println!("🔑 [FHE Phase 1/3] Generating TFHE Keys & Encrypting Input Data...");
    let setup_start = Instant::now();

    let config = ConfigBuilder::default().build();
    let client_key = ClientKey::generate(config);
    let compressed_server_key = CompressedServerKey::new(&client_key);
    let gpu_server_key = compressed_server_key.decompress_to_gpu();
    set_server_key(gpu_server_key);

    let start_point: Vec<i8> = vec![2, 4, 3, 7, 0, 5, 1, 6, 1];
    let desti_point: Vec<i8> = vec![1, 2, 3, 4, 0, 5, 6, 7, 1];

    let enc_zero = FheInt8::try_encrypt_trivial(0).unwrap();
    let enc_one = FheInt8::try_encrypt_trivial(1).unwrap();
    let enc_spoint = enc_vec(&start_point, &client_key);
    let enc_dpoint = enc_vec(&desti_point, &client_key);

    let setup_time = setup_start.elapsed();
    println!("  └─ Setup Completed (Key Gen + Encrypt): {:.4}s\n", setup_time.as_secs_f64());

    println!("🔄 [FHE Phase 2/3] Entering Interactive Helper Loop...");
    let helper_start = Instant::now();

    let mut stream = TcpStream::connect("127.0.0.1:8080").expect("Failed to connect to server");

    let init_data = InitPacket {
        compressed_server_key,
        enc_spoint,
        enc_dpoint,
        enc_zero,
        enc_one,
    };
    send_msg(&mut stream, &init_data);
    println!("Encrypted data sent. Entering client helper loop\n");

    loop {
        let enc_min_idx: FheInt32 = recv_msg(&mut stream);
        let min_idx: i32 = FheInt32::decrypt(&enc_min_idx, &client_key);
        send_msg(&mut stream, &min_idx);

        let check_req: CheckReq = recv_msg(&mut stream);
        let pass_sign = FheBool::decrypt(&check_req.is_enc, &client_key);
        let dec_h: i8 = FheInt8::decrypt(&check_req.enc_h, &client_key);

        // 서버가 요구하는 CheckResp 구조체에 맞게 pass_sign과 dec_h 전달
        send_msg(&mut stream, &CheckResp { pass_sign, dec_h });

        if dec_h == 0 {
            println!("  └─ Destination reached! Receiving final path.\n");
            break;
        }
    }

    let helper_time = helper_start.elapsed();

    println!("🔓 [FHE Phase 3/3] Receiving & Decrypting Path Solution...\n");
    let raw_path: Vec<Vec<FheInt8>> = recv_msg(&mut stream);
    let mut optimal_path: Vec<Vec<i8>> = raw_path
        .iter()
        .map(|state| dec_vec(state, &client_key))
        .collect();
    optimal_path.reverse();

    println!("🧩 TFHE Decrypted Optimal Path Steps:");
    for (i, state) in optimal_path.iter().enumerate() {
        println!("{}, {:?}", i, state); // 애니메이션 스크립트 연동을 위한 출력 형식 유지
    }

    let total_fhe_time = setup_time + helper_time;
    let plaintext_baseline = 0.001296;

    println!("\n===================================================");
    println!("📊 COMPREHENSIVE BENCHMARK OVERHEAD REPORT");
    println!("===================================================");
    println!("🔓 Plaintext A* Total Time  : {:.6}s", plaintext_baseline);
    println!("🔒 TFHE-rs A* Total Time     : {:.6}s", total_fhe_time.as_secs_f64());
    println!("   ├── Key Gen & Setup Time : {:.6}s ({:.1}%)", setup_time.as_secs_f64(), (setup_time.as_secs_f64() / total_fhe_time.as_secs_f64()) * 100.0);
    println!("   └── Interactive Search   : {:.6}s ({:.1}%)", helper_time.as_secs_f64(), (helper_time.as_secs_f64() / total_fhe_time.as_secs_f64()) * 100.0);
    println!("---------------------------------------------------");
    println!("📈 Performance Gap Ratio    : {:.2}x slower in FHE Mode", total_fhe_time.as_secs_f64() / plaintext_baseline);
    println!("===================================================\n");
}