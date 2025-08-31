use litesvm::LiteSVM;
use litesvm_token::{
    CreateMint, CreateAssociatedTokenAccount, MintTo, 
    get_spl_account, spl_token::{self, state::Account}
};
use solana_sdk::{
    self, 
    signature::Keypair, 
    signer::Signer, 
    pubkey::Pubkey,
    instruction::{AccountMeta, Instruction},
    transaction::Transaction,
    system_program,
    clock::Clock,
};

use blueshift_pinocchio_escrow;

// Constants
const MAKE_DISCRIMINATOR: u8 = 0;
const TAKE_DISCRIMINATOR: u8 = 1;
const REFUND_DISCRIMINATOR: u8 = 2;

// Helper function to build the program .so path
fn get_program_path() -> String {
    // Adjust this path based on your build output
    "target/deploy/blueshift_pinocchio_escrow.so".to_string()
}

// Helper function to derive escrow PDA
fn derive_escrow_pda(maker: &Pubkey, seed: u64, program_id: &Pubkey) -> (Pubkey, u8) {
    let seed_bytes = seed.to_le_bytes();
    Pubkey::find_program_address(
        &[
            b"escrow",
            maker.as_ref(),
            &seed_bytes,
        ],
        program_id,
    )
}

// Helper function to get associated token account address
fn get_associated_token_address(owner: &Pubkey, mint: &Pubkey) -> Pubkey {
    spl_associated_token_account::get_associated_token_address(owner, mint)
}

// Helper function to build Make instruction data
fn build_make_instruction_data(seed: u64, receive: u64, amount: u64, expiry: i64) -> Vec<u8> {
    let mut data = Vec::with_capacity(33);
    data.push(MAKE_DISCRIMINATOR);
    data.extend_from_slice(&seed.to_le_bytes());
    data.extend_from_slice(&receive.to_le_bytes());
    data.extend_from_slice(&amount.to_le_bytes());
    data.extend_from_slice(&expiry.to_le_bytes());
    data
}

// Helper function to build Take instruction data
fn build_take_instruction_data() -> Vec<u8> {
    vec![TAKE_DISCRIMINATOR]
}

// Helper function to build Refund instruction data
fn build_refund_instruction_data() -> Vec<u8> {
    vec![REFUND_DISCRIMINATOR]
}

#[test]
fn test_make_instruction() {
    let mut svm = LiteSVM::new();
    
    // Load the escrow program
    let program_id = Pubkey::from(blueshift_pinocchio_escrow::ID);
    let program_bytes = std::fs::read(get_program_path()).expect("Failed to read program file");
    svm.add_program(program_id, &program_bytes);

    // Create keypairs
    let payer = Keypair::new();
    let maker = Keypair::new();
    
    // Fund accounts
    svm.airdrop(&payer.pubkey(), 10_000_000_000).unwrap();
    svm.airdrop(&maker.pubkey(), 10_000_000_000).unwrap();

    // Create token mints
    let mint_a = CreateMint::new(&mut svm, &payer)
        .decimals(6)
        .send()
        .unwrap();
    
    let mint_b = CreateMint::new(&mut svm, &payer)
        .decimals(6)
        .send()
        .unwrap();

    // Create maker's ATA for mint_a
    let maker_ata_a = CreateAssociatedTokenAccount::new(&mut svm, &payer, &mint_a)
        .owner(&maker.pubkey())
        .send()
        .unwrap();

    // Mint tokens to maker
    let deposit_amount = 1_000_000; // 1 token with 6 decimals
    MintTo::new(&mut svm, &payer, &mint_a, &maker_ata_a, deposit_amount)
        .send()
        .unwrap();

    // Derive PDAs
    let seed = 42u64;
    let (escrow_pda, _bump) = derive_escrow_pda(&maker.pubkey(), seed, &program_id);
    let vault_ata = get_associated_token_address(&escrow_pda, &mint_a);

    // Build Make instruction
    let receive_amount = 2_000_000; // 2 tokens of mint_b
    let expiry = 0i64; // No expiry
    let instruction_data = build_make_instruction_data(seed, receive_amount, deposit_amount, expiry);

    let accounts = vec![
        AccountMeta::new(maker.pubkey(), true),
        AccountMeta::new(escrow_pda, false),
        AccountMeta::new_readonly(mint_a, false),
        AccountMeta::new_readonly(mint_b, false),
        AccountMeta::new(maker_ata_a, false),
        AccountMeta::new(vault_ata, false),
        AccountMeta::new_readonly(system_program::id(), false),
        AccountMeta::new_readonly(spl_token::id(), false),
        AccountMeta::new_readonly(spl_associated_token_account::id(), false),
    ];

    let make_instruction = Instruction {
        program_id,
        accounts,
        data: instruction_data,
    };

    // Execute Make transaction
    let tx = Transaction::new_signed_with_payer(
        &[make_instruction],
        Some(&maker.pubkey()),
        &[&maker],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(tx);
    assert!(result.is_ok(), "Make instruction failed: {:?}", result);

    // Verify vault received tokens
    let vault_account: Account = get_spl_account(&svm, &vault_ata).unwrap();
    assert_eq!(vault_account.amount, deposit_amount, "Vault should have received tokens");

    // Verify maker's balance decreased
    let maker_account: Account = get_spl_account(&svm, &maker_ata_a).unwrap();
    assert_eq!(maker_account.amount, 0, "Maker's balance should be 0 after deposit");
}

#[test]
fn test_take_instruction() {
    let mut svm = LiteSVM::new();
    
    // Load the escrow program
    let program_id = Pubkey::from(blueshift_pinocchio_escrow::ID);
    let program_bytes = std::fs::read(get_program_path()).expect("Failed to read program file");
    svm.add_program(program_id, &program_bytes);

    // Create keypairs
    let payer = Keypair::new();
    let maker = Keypair::new();
    let taker = Keypair::new();
    
    // Fund accounts
    svm.airdrop(&payer.pubkey(), 10_000_000_000).unwrap();
    svm.airdrop(&maker.pubkey(), 10_000_000_000).unwrap();
    svm.airdrop(&taker.pubkey(), 10_000_000_000).unwrap();

    // Create token mints
    let mint_a = CreateMint::new(&mut svm, &payer)
        .decimals(6)
        .send()
        .unwrap();
    
    let mint_b = CreateMint::new(&mut svm, &payer)
        .decimals(6)
        .send()
        .unwrap();

    // Create ATAs
    let maker_ata_a = CreateAssociatedTokenAccount::new(&mut svm, &payer, &mint_a)
        .owner(&maker.pubkey())
        .send()
        .unwrap();

    let maker_ata_b = CreateAssociatedTokenAccount::new(&mut svm, &payer, &mint_b)
        .owner(&maker.pubkey())
        .send()
        .unwrap();

    let taker_ata_a = CreateAssociatedTokenAccount::new(&mut svm, &payer, &mint_a)
        .owner(&taker.pubkey())
        .send()
        .unwrap();

    let taker_ata_b = CreateAssociatedTokenAccount::new(&mut svm, &payer, &mint_b)
        .owner(&taker.pubkey())
        .send()
        .unwrap();

    // Mint tokens
    let deposit_amount = 1_000_000; // 1 token with 6 decimals
    let receive_amount = 2_000_000; // 2 tokens with 6 decimals
    
    MintTo::new(&mut svm, &payer, &mint_a, &maker_ata_a, deposit_amount)
        .send()
        .unwrap();
    
    MintTo::new(&mut svm, &payer, &mint_b, &taker_ata_b, receive_amount)
        .send()
        .unwrap();

    // First, create the escrow (Make instruction)
    let seed = 123u64;
    let (escrow_pda, _bump) = derive_escrow_pda(&maker.pubkey(), seed, &program_id);
    let vault_ata = get_associated_token_address(&escrow_pda, &mint_a);

    let expiry = 0i64; // No expiry
    let make_data = build_make_instruction_data(seed, receive_amount, deposit_amount, expiry);

    let make_accounts = vec![
        AccountMeta::new(maker.pubkey(), true),
        AccountMeta::new(escrow_pda, false),
        AccountMeta::new_readonly(mint_a, false),
        AccountMeta::new_readonly(mint_b, false),
        AccountMeta::new(maker_ata_a, false),
        AccountMeta::new(vault_ata, false),
        AccountMeta::new_readonly(system_program::id(), false),
        AccountMeta::new_readonly(spl_token::id(), false),
        AccountMeta::new_readonly(spl_associated_token_account::id(), false),
    ];

    let make_instruction = Instruction {
        program_id,
        accounts: make_accounts,
        data: make_data,
    };

    let make_tx = Transaction::new_signed_with_payer(
        &[make_instruction],
        Some(&maker.pubkey()),
        &[&maker],
        svm.latest_blockhash(),
    );

    svm.send_transaction(make_tx).unwrap();

    // Now execute Take instruction
    let take_data = build_take_instruction_data();

    let take_accounts = vec![
        AccountMeta::new(taker.pubkey(), true),
        AccountMeta::new(maker.pubkey(), false),
        AccountMeta::new(escrow_pda, false),
        AccountMeta::new_readonly(mint_a, false),
        AccountMeta::new_readonly(mint_b, false),
        AccountMeta::new(vault_ata, false),
        AccountMeta::new(taker_ata_a, false),
        AccountMeta::new(taker_ata_b, false),
        AccountMeta::new(maker_ata_b, false),
        AccountMeta::new_readonly(system_program::id(), false),
        AccountMeta::new_readonly(spl_token::id(), false),
        AccountMeta::new_readonly(spl_associated_token_account::id(), false),
    ];

    let take_instruction = Instruction {
        program_id,
        accounts: take_accounts,
        data: take_data,
    };

    let take_tx = Transaction::new_signed_with_payer(
        &[take_instruction],
        Some(&taker.pubkey()),
        &[&taker],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(take_tx);
    assert!(result.is_ok(), "Take instruction failed: {:?}", result);

    // Verify token transfers
    let taker_account_a: Account = get_spl_account(&svm, &taker_ata_a).unwrap();
    assert_eq!(taker_account_a.amount, deposit_amount, "Taker should have received mint_a tokens");

    let maker_account_b: Account = get_spl_account(&svm, &maker_ata_b).unwrap();
    assert_eq!(maker_account_b.amount, receive_amount, "Maker should have received mint_b tokens");

    let taker_account_b: Account = get_spl_account(&svm, &taker_ata_b).unwrap();
    assert_eq!(taker_account_b.amount, 0, "Taker's mint_b balance should be 0");
}

#[test]
fn test_refund_instruction() {
    let mut svm = LiteSVM::new();
    
    // Load the escrow program
    let program_id = Pubkey::from(blueshift_pinocchio_escrow::ID);
    let program_bytes = std::fs::read(get_program_path()).expect("Failed to read program file");
    svm.add_program(program_id, &program_bytes);

    // Create keypairs
    let payer = Keypair::new();
    let maker = Keypair::new();
    
    // Fund accounts
    svm.airdrop(&payer.pubkey(), 10_000_000_000).unwrap();
    svm.airdrop(&maker.pubkey(), 10_000_000_000).unwrap();

    // Create token mints
    let mint_a = CreateMint::new(&mut svm, &payer)
        .decimals(6)
        .send()
        .unwrap();
    
    let mint_b = CreateMint::new(&mut svm, &payer)
        .decimals(6)
        .send()
        .unwrap();

    // Create maker's ATA for mint_a
    let maker_ata_a = CreateAssociatedTokenAccount::new(&mut svm, &payer, &mint_a)
        .owner(&maker.pubkey())
        .send()
        .unwrap();

    // Mint tokens to maker
    let deposit_amount = 1_000_000; // 1 token with 6 decimals
    MintTo::new(&mut svm, &payer, &mint_a, &maker_ata_a, deposit_amount)
        .send()
        .unwrap();

    // First, create the escrow (Make instruction)
    let seed = 456u64;
    let (escrow_pda, _bump) = derive_escrow_pda(&maker.pubkey(), seed, &program_id);
    let vault_ata = get_associated_token_address(&escrow_pda, &mint_a);

    let receive_amount = 2_000_000;
    let expiry = 0i64;
    let make_data = build_make_instruction_data(seed, receive_amount, deposit_amount, expiry);

    let make_accounts = vec![
        AccountMeta::new(maker.pubkey(), true),
        AccountMeta::new(escrow_pda, false),
        AccountMeta::new_readonly(mint_a, false),
        AccountMeta::new_readonly(mint_b, false),
        AccountMeta::new(maker_ata_a, false),
        AccountMeta::new(vault_ata, false),
        AccountMeta::new_readonly(system_program::id(), false),
        AccountMeta::new_readonly(spl_token::id(), false),
        AccountMeta::new_readonly(spl_associated_token_account::id(), false),
    ];

    let make_instruction = Instruction {
        program_id,
        accounts: make_accounts,
        data: make_data,
    };

    let make_tx = Transaction::new_signed_with_payer(
        &[make_instruction],
        Some(&maker.pubkey()),
        &[&maker],
        svm.latest_blockhash(),
    );

    svm.send_transaction(make_tx).unwrap();

    // Verify tokens were deposited
    let vault_account: Account = get_spl_account(&svm, &vault_ata).unwrap();
    assert_eq!(vault_account.amount, deposit_amount, "Vault should have tokens before refund");

    // Now execute Refund instruction
    let refund_data = build_refund_instruction_data();

    let refund_accounts = vec![
        AccountMeta::new(maker.pubkey(), true),
        AccountMeta::new(escrow_pda, false),
        AccountMeta::new_readonly(mint_a, false),
        AccountMeta::new(vault_ata, false),
        AccountMeta::new(maker_ata_a, false),
        AccountMeta::new_readonly(system_program::id(), false),
        AccountMeta::new_readonly(spl_token::id(), false),
        AccountMeta::new_readonly(spl_associated_token_account::id(), false),
    ];

    let refund_instruction = Instruction {
        program_id,
        accounts: refund_accounts,
        data: refund_data,
    };

    let refund_tx = Transaction::new_signed_with_payer(
        &[refund_instruction],
        Some(&maker.pubkey()),
        &[&maker],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(refund_tx);
    assert!(result.is_ok(), "Refund instruction failed: {:?}", result);

    // Verify tokens were refunded
    let maker_account: Account = get_spl_account(&svm, &maker_ata_a).unwrap();
    assert_eq!(maker_account.amount, deposit_amount, "Maker should have received tokens back");
}

#[test]
fn test_expired_escrow() {
    let mut svm = LiteSVM::new();
    
    // Load the escrow program
    let program_id = Pubkey::from(blueshift_pinocchio_escrow::ID);
    let program_bytes = std::fs::read(get_program_path()).expect("Failed to read program file");
    svm.add_program(program_id, &program_bytes);

    // Create keypairs
    let payer = Keypair::new();
    let maker = Keypair::new();
    let taker = Keypair::new();
    
    // Fund accounts
    svm.airdrop(&payer.pubkey(), 10_000_000_000).unwrap();
    svm.airdrop(&maker.pubkey(), 10_000_000_000).unwrap();
    svm.airdrop(&taker.pubkey(), 10_000_000_000).unwrap();

    // Create token mints
    let mint_a = CreateMint::new(&mut svm, &payer)
        .decimals(6)
        .send()
        .unwrap();
    
    let mint_b = CreateMint::new(&mut svm, &payer)
        .decimals(6)
        .send()
        .unwrap();

    // Create ATAs
    let maker_ata_a = CreateAssociatedTokenAccount::new(&mut svm, &payer, &mint_a)
        .owner(&maker.pubkey())
        .send()
        .unwrap();

    let taker_ata_b = CreateAssociatedTokenAccount::new(&mut svm, &payer, &mint_b)
        .owner(&taker.pubkey())
        .send()
        .unwrap();

    // Mint tokens
    let deposit_amount = 1_000_000;
    let receive_amount = 2_000_000;
    
    MintTo::new(&mut svm, &payer, &mint_a, &maker_ata_a, deposit_amount)
        .send()
        .unwrap();
    
    MintTo::new(&mut svm, &payer, &mint_b, &taker_ata_b, receive_amount)
        .send()
        .unwrap();

    // Create escrow with expiry in the past
    let seed = 789u64;
    let (escrow_pda, _bump) = derive_escrow_pda(&maker.pubkey(), seed, &program_id);
    let vault_ata = get_associated_token_address(&escrow_pda, &mint_a);

    // Set expiry to 1 second in the future (we'll advance clock later)
    let current_clock = svm.get_sysvar::<Clock>();
    let expiry = current_clock.unix_timestamp + 10; // 10 seconds in the future
    
    let make_data = build_make_instruction_data(seed, receive_amount, deposit_amount, expiry);

    let make_accounts = vec![
        AccountMeta::new(maker.pubkey(), true),
        AccountMeta::new(escrow_pda, false),
        AccountMeta::new_readonly(mint_a, false),
        AccountMeta::new_readonly(mint_b, false),
        AccountMeta::new(maker_ata_a, false),
        AccountMeta::new(vault_ata, false),
        AccountMeta::new_readonly(system_program::id(), false),
        AccountMeta::new_readonly(spl_token::id(), false),
        AccountMeta::new_readonly(spl_associated_token_account::id(), false),
    ];

    let make_instruction = Instruction {
        program_id,
        accounts: make_accounts,
        data: make_data,
    };

    let make_tx = Transaction::new_signed_with_payer(
        &[make_instruction],
        Some(&maker.pubkey()),
        &[&maker],
        svm.latest_blockhash(),
    );

    svm.send_transaction(make_tx).unwrap();

    // Advance the clock to ensure expiry (past the 10 second expiry)
    svm.set_sysvar(&Clock {
        unix_timestamp: current_clock.unix_timestamp + 20, // 20 seconds forward, past the 10 second expiry
        ..current_clock
    });

    // Try to take - should fail due to expiry
    let taker_ata_a = CreateAssociatedTokenAccount::new(&mut svm, &payer, &mint_a)
        .owner(&taker.pubkey())
        .send()
        .unwrap();

    let maker_ata_b = CreateAssociatedTokenAccount::new(&mut svm, &payer, &mint_b)
        .owner(&maker.pubkey())
        .send()
        .unwrap();

    let take_data = build_take_instruction_data();

    let take_accounts = vec![
        AccountMeta::new(taker.pubkey(), true),
        AccountMeta::new(maker.pubkey(), false),
        AccountMeta::new(escrow_pda, false),
        AccountMeta::new_readonly(mint_a, false),
        AccountMeta::new_readonly(mint_b, false),
        AccountMeta::new(vault_ata, false),
        AccountMeta::new(taker_ata_a, false),
        AccountMeta::new(taker_ata_b, false),
        AccountMeta::new(maker_ata_b, false),
        AccountMeta::new_readonly(system_program::id(), false),
        AccountMeta::new_readonly(spl_token::id(), false),
        AccountMeta::new_readonly(spl_associated_token_account::id(), false),
    ];

    let take_instruction = Instruction {
        program_id,
        accounts: take_accounts,
        data: take_data,
    };

    let take_tx = Transaction::new_signed_with_payer(
        &[take_instruction],
        Some(&taker.pubkey()),
        &[&taker],
        svm.latest_blockhash(),
    );

    // This should fail because escrow is expired
    let result = svm.send_transaction(take_tx);
    if result.is_ok() {
        panic!("Take should fail for expired escrow, but it succeeded!");
    }

    // Refund should still work
    let refund_data = build_refund_instruction_data();

    let refund_accounts = vec![
        AccountMeta::new(maker.pubkey(), true),
        AccountMeta::new(escrow_pda, false),
        AccountMeta::new_readonly(mint_a, false),
        AccountMeta::new(vault_ata, false),
        AccountMeta::new(maker_ata_a, false),
        AccountMeta::new_readonly(system_program::id(), false),
        AccountMeta::new_readonly(spl_token::id(), false),
        AccountMeta::new_readonly(spl_associated_token_account::id(), false),
    ];

    let refund_instruction = Instruction {
        program_id,
        accounts: refund_accounts,
        data: refund_data,
    };

    let refund_tx = Transaction::new_signed_with_payer(
        &[refund_instruction],
        Some(&maker.pubkey()),
        &[&maker],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(refund_tx);
    assert!(result.is_ok(), "Refund should succeed for expired escrow");
}

#[test]
fn test_invalid_signer_refund() {
    let mut svm = LiteSVM::new();
    
    // Load the escrow program
    let program_id = Pubkey::from(blueshift_pinocchio_escrow::ID);
    let program_bytes = std::fs::read(get_program_path()).expect("Failed to read program file");
    svm.add_program(program_id, &program_bytes);

    // Create keypairs
    let payer = Keypair::new();
    let maker = Keypair::new();
    let attacker = Keypair::new();
    
    // Fund accounts
    svm.airdrop(&payer.pubkey(), 10_000_000_000).unwrap();
    svm.airdrop(&maker.pubkey(), 10_000_000_000).unwrap();
    svm.airdrop(&attacker.pubkey(), 10_000_000_000).unwrap();

    // Create token mints
    let mint_a = CreateMint::new(&mut svm, &payer)
        .decimals(6)
        .send()
        .unwrap();
    
    let mint_b = CreateMint::new(&mut svm, &payer)
        .decimals(6)
        .send()
        .unwrap();

    // Create maker's ATA for mint_a
    let maker_ata_a = CreateAssociatedTokenAccount::new(&mut svm, &payer, &mint_a)
        .owner(&maker.pubkey())
        .send()
        .unwrap();

    // Create attacker's ATA for mint_a (to try to steal tokens)
    let attacker_ata_a = CreateAssociatedTokenAccount::new(&mut svm, &payer, &mint_a)
        .owner(&attacker.pubkey())
        .send()
        .unwrap();

    // Mint tokens to maker
    let deposit_amount = 1_000_000;
    MintTo::new(&mut svm, &payer, &mint_a, &maker_ata_a, deposit_amount)
        .send()
        .unwrap();

    // Create the escrow
    let seed = 999u64;
    let (escrow_pda, _bump) = derive_escrow_pda(&maker.pubkey(), seed, &program_id);
    let vault_ata = get_associated_token_address(&escrow_pda, &mint_a);

    let receive_amount = 2_000_000;
    let expiry = 0i64;
    let make_data = build_make_instruction_data(seed, receive_amount, deposit_amount, expiry);

    let make_accounts = vec![
        AccountMeta::new(maker.pubkey(), true),
        AccountMeta::new(escrow_pda, false),
        AccountMeta::new_readonly(mint_a, false),
        AccountMeta::new_readonly(mint_b, false),
        AccountMeta::new(maker_ata_a, false),
        AccountMeta::new(vault_ata, false),
        AccountMeta::new_readonly(system_program::id(), false),
        AccountMeta::new_readonly(spl_token::id(), false),
        AccountMeta::new_readonly(spl_associated_token_account::id(), false),
    ];

    let make_instruction = Instruction {
        program_id,
        accounts: make_accounts,
        data: make_data,
    };

    let make_tx = Transaction::new_signed_with_payer(
        &[make_instruction],
        Some(&maker.pubkey()),
        &[&maker],
        svm.latest_blockhash(),
    );

    svm.send_transaction(make_tx).unwrap();

    // Try to refund with wrong signer (attacker instead of maker)
    let refund_data = build_refund_instruction_data();

    let refund_accounts = vec![
        AccountMeta::new(attacker.pubkey(), true), // Wrong signer!
        AccountMeta::new(escrow_pda, false),
        AccountMeta::new_readonly(mint_a, false),
        AccountMeta::new(vault_ata, false),
        AccountMeta::new(attacker_ata_a, false), // Trying to steal to attacker's account
        AccountMeta::new_readonly(system_program::id(), false),
        AccountMeta::new_readonly(spl_token::id(), false),
        AccountMeta::new_readonly(spl_associated_token_account::id(), false),
    ];

    let refund_instruction = Instruction {
        program_id,
        accounts: refund_accounts,
        data: refund_data,
    };

    let refund_tx = Transaction::new_signed_with_payer(
        &[refund_instruction],
        Some(&attacker.pubkey()),
        &[&attacker],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(refund_tx);
    assert!(result.is_err(), "Refund should fail with wrong signer");

    // Verify tokens are still in vault
    let vault_account: Account = get_spl_account(&svm, &vault_ata).unwrap();
    assert_eq!(vault_account.amount, deposit_amount, "Tokens should still be in vault");
}