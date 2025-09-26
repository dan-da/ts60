use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use clap::Parser;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::net::lookup_host;
use tokio_modbus::prelude::*;
use rusqlite::Connection;

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Hostname or IP address of the EMC-1
    #[arg(short = 'H', long)]
    host: String,

    /// Polling interval in seconds
    #[arg(short, long, default_value_t = 5)]
    interval: u64,

    /// Path to the SQLite database file
    #[arg(short, long, default_value = "db_file.db")]
    db_file: String,
}

// --- Modbus Register & Scaling Definitions ---
// This model is based on the official Morningstar documentation for the TriStar
// controller family, which specifies fixed scaling constants.

// The raw, unscaled 16-bit battery voltage integer (ADC value). This address was
// confirmed as the correct source for live data from diagnostic logs.
const BATT_V_RAW_ADDR: u16 = 0x0008;

// The raw, unscaled 16-bit battery charge current integer (ADC value). This address
// was also confirmed as the correct source for live data from diagnostic logs.
const BATT_I_RAW_ADDR: u16 = 0x000B;


// --- Documented Scaling Constants ---
// These scaling constants are explicitly provided in the Morningstar Modbus documentation.
// The formula is: Final Value = (Raw_Value * SCALE_CONSTANT) / 32768.0
const VOLTAGE_SCALE_CONSTANT: f64 = 96.667;
const CURRENT_SCALE_CONSTANT: f64 = 66.667; // Corrected value for charge current
const DIVISOR: f64 = 32768.0; // This is 2^15, as specified in the docs.


// The Modbus Slave ID for a single controller connected to an EMC-1 is typically 1.
const SLAVE_ID: u8 = 1;

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    init_db(&args.db_file)?;

    println!("Starting data collection for TriStar TS-60 (Documented Formula Model)...");
    println!("Using documented scale constants: V={}, A={}", VOLTAGE_SCALE_CONSTANT, CURRENT_SCALE_CONSTANT);
    println!("Polling every {} seconds.", args.interval);

    let mut interval = tokio::time::interval(Duration::from_secs(args.interval));

    loop {
        interval.tick().await;
        if let Err(e) = collect_and_log(&args.host, &args.db_file).await {
            eprintln!("Error in polling loop: {}", e);
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }
}

/// Handles the entire data collection process for a single poll.
async fn collect_and_log(host: &str, db_file: &str) -> Result<()> {
    // Establish a new connection for every poll to prevent stale/cached data.
    let socket_addr = lookup_host(format!("{}:502", host))
        .await?
        .next()
        .context("Failed to resolve host")?;
    let mut ctx = tcp::connect_slave(socket_addr, Slave(SLAVE_ID)).await?;

    // Read the latest raw 16-bit integer values from the correct registers.
    let voltage_raw = ctx.read_holding_registers(BATT_V_RAW_ADDR, 1).await??[0];
    let current_raw = ctx.read_holding_registers(BATT_I_RAW_ADDR, 1).await??[0];
    let now = Utc::now();

    println!("\n[{}]", now);
    println!("  - Raw ADC values read: Voltage={}, Current={}", voltage_raw, current_raw);
    
    // Apply the documented formula: (Raw * Constant) / Divisor
    let voltage = (voltage_raw as f64 * VOLTAGE_SCALE_CONSTANT) / DIVISOR;
    // Use the separate, correct constant for the amperage calculation.
    let current = (current_raw as f64 * CURRENT_SCALE_CONSTANT) / DIVISOR;

    println!("  -> Scaled values: Voltage={:.2}V, Current={:.2}A", voltage, current);

    // Write the final, corrected values to the database.
    let conn = Connection::open(db_file)?;
    conn.execute(
        "INSERT INTO battery_data (timestamp, voltage, amperage) VALUES (?1, ?2, ?3)",
        (now.to_rfc3339(), voltage, current),
    )?;

    Ok(())
}

fn init_db(db_file: &str) -> Result<()> {
    let conn = Connection::open(db_file)?;
    conn.execute(
        "CREATE TABLE IF NOT EXISTS battery_data (
            timestamp TEXT PRIMARY KEY,
            voltage REAL NOT NULL,
            amperage REAL NOT NULL
        )",
        (),
    )?;
    Ok(())
}


