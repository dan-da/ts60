use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Duration, Local, NaiveDateTime, Utc};
use clap::{Parser};
use plotters::prelude::*;
use rusqlite::{params, Connection};

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Start time for the graph in "YYYY-MM-DD HH:MM:SS" format. Defaults to one week ago.
    #[arg(long)]
    start_time: Option<String>,

    /// End time for the graph in "YYYY-MM-DD HH:MM:SS" format. Defaults to now.
    #[arg(long)]
    end_time: Option<String>,

    /// The nominal voltage of the battery system (12, 24, or 48).
    #[arg(long, default_value_t = 48, value_parser = parse_nominal_voltage)]
    nominal_voltage: u64,

    /// Path to the SQLite database file
    #[arg(short, long, default_value = "db_file.db")]
    db_file: String,

    /// Output file name for the SVG graph
    #[arg(short, long, default_value = "battery_graph.svg")]
    output: String,
}

/// Custom parser for clap to validate the nominal_voltage argument.
fn parse_nominal_voltage(s: &str) -> Result<u64, String> {
    let n: u64 = s.parse().map_err(|_| format!("`{}` isn't a valid number", s))?;
    if [12, 24, 48].contains(&n) {
        Ok(n)
    } else {
        Err(format!("nominal voltage must be one of 12, 24, or 48"))
    }
}

fn main() -> Result<()> {
    let args = Args::parse();

    // --- Time Range Calculation (Interpreted as Local Time) ---
    // User-provided times are parsed as local time. Defaults are also in local time.
    let end_time_local = match args.end_time {
        Some(time_str) => NaiveDateTime::parse_from_str(&time_str, "%Y-%m-%d %H:%M:%S")
            .context("Failed to parse end time string")?
            .and_local_timezone(Local)
            .unwrap(),
        None => Local::now(),
    };

    let start_time_local = match args.start_time {
        Some(time_str) => NaiveDateTime::parse_from_str(&time_str, "%Y-%m-%d %H:%M:%S")
            .context("Failed to parse start time string")?
            .and_local_timezone(Local)
            .unwrap(),
        None => end_time_local - Duration::weeks(1),
    };

    // Convert to UTC for the database query, as timestamps are stored in UTC.
    let start_time_utc = start_time_local.with_timezone(&Utc);
    let end_time_utc = end_time_local.with_timezone(&Utc);
    
    println!("Generating graph for time range: {} to {}", start_time_local, end_time_local);

    // --- Database Query ---
    // The database stores timestamps in UTC, so we query using the UTC times.
    let conn = Connection::open(&args.db_file)?;
    let mut stmt = conn.prepare("SELECT timestamp, voltage, amperage FROM battery_data WHERE timestamp >= ?1 AND timestamp <= ?2 ORDER BY timestamp ASC")?;
    let data_iter = stmt.query_map(params![start_time_utc.to_rfc3339(), end_time_utc.to_rfc3339()], |row| {
        let timestamp_str: String = row.get(0)?;
        let voltage: f64 = row.get(1)?;
        let amperage: f64 = row.get(2)?;
        // Parse the UTC timestamp from the DB, then convert it to the local timezone for plotting.
        Ok((
            DateTime::parse_from_rfc3339(&timestamp_str)
                .unwrap()
                .with_timezone(&Local),
            voltage,
            amperage,
        ))
    })?;

    let data_points: Vec<(DateTime<Local>, f64, f64)> = data_iter.collect::<Result<_, _>>()?;

    if data_points.len() < 2 {
        return Err(anyhow!(
            "Not enough data points ({}) in the selected time range to create a graph.",
            data_points.len()
        ));
    }

    // --- Calculate Minimum Voltage for Y-Axis ---
    let nominal_multiplier = args.nominal_voltage / 12;
    let min_voltage = (10 * nominal_multiplier) as f64;
    println!("Minimum voltage for Y-axis set to: {}V", min_voltage);

    // --- Graph Creation ---
    create_graph(&data_points, &args.output, start_time_local, end_time_local, min_voltage)
        .context("Failed to create the SVG graph")?;

    println!("Successfully created graph at {}", args.output);
    Ok(())
}

fn create_graph(
    data_points: &[(DateTime<Local>, f64, f64)],
    output_path: &str,
    start_time: DateTime<Local>,
    end_time: DateTime<Local>,
    min_voltage: f64,
) -> anyhow::Result<()> {
    let root = SVGBackend::new(output_path, (1280, 720)).into_drawing_area();
    root.fill(&WHITE)?;

    // --- Axis Range Calculation ---
    // The Y-axis for voltage now starts at the calculated minimum.
    // The Y-axis for amperage still starts at 0.
    let y_max_v = data_points.iter().map(|(_, v, _)| *v).fold(0.0f64, |a, b| a.max(b));
    let y_max_a = data_points.iter().map(|(_, _, a)| *a).fold(0.0f64, |a, b| a.max(b));

    // Add 5% padding to the top of the axes to prevent the line from touching the edge.
    let y_max_v_padded = y_max_v * 1.05;
    let y_max_a_padded = y_max_a * 1.05;

    // --- Chart Configuration ---
    let mut chart = ChartBuilder::on(&root)
        .caption("Battery Voltage and Current", ("sans-serif", 40).into_font())
        .margin(20)
        .x_label_area_size(40)
        .y_label_area_size(80)
        .right_y_label_area_size(80)
        // Set the Y-axis for Voltage to start at the calculated min_voltage.
        .build_cartesian_2d(start_time..end_time, min_voltage..y_max_v_padded)?
        // Set the secondary Y-axis for Amperage to start at 0.0.
        .set_secondary_coord(start_time..end_time, 0.0..y_max_a_padded);

    // --- Primary (Voltage) Axis and Series ---
    chart
        .configure_mesh()
        .x_labels(10) // More labels on the x-axis for better time readability
        .x_label_formatter(&|dt| dt.format("%-I:%M %p").to_string()) // Format time as "H:MM AM/PM"
        .y_desc("Voltage (V)")
        .y_label_style(("sans-serif", 20).into_font().color(&BLUE))
        .y_labels(10)
        .draw()?;

    chart.draw_series(LineSeries::new(
        data_points.iter().map(|(t, v, _)| (*t, *v)),
        &BLUE,
    ))?
    .label("Voltage")
    .legend(|(x, y)| PathElement::new(vec![(x, y), (x + 20, y)], &BLUE));

    // --- Secondary (Amperage) Axis and Series ---
    chart
        .configure_secondary_axes()
        .y_desc("Amperage (A)")
        .label_style(("sans-serif", 20).into_font().color(&RED))
        .y_labels(10)
        .draw()?;

    chart.draw_secondary_series(LineSeries::new(
        data_points.iter().map(|(t, _, a)| (*t, *a)),
        &RED,
    ))?
    .label("Amperage")
    .legend(|(x, y)| PathElement::new(vec![(x, y), (x + 20, y)], &RED));
    
    // --- Legend ---
    chart
        .configure_series_labels()
        .background_style(&WHITE.mix(0.8))
        .border_style(&BLACK)
        .draw()?;

    root.present()?;
    Ok(())
}



