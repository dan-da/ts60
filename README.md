# Morningstar Data Grapher

This project contains two command-line utilities for logging and visualizing battery data from a Morningstar EMC-1 device connected to a morningstar TS-60 charge controller.

## Architecture

1.  `log-data`: A long-running process that polls the device for real-time battery voltage and amperage at a configurable interval. It stores this timestamped data in a local SQLite database file.
2.  `graph-data`: An on-demand utility that reads the SQLite database and generates an SVG line graph for a specified time range.

This two-part design allows for continuous, robust data collection without interruption, while graphing can be done separately at any time.

## How to Build

1.  Ensure you have Rust installed (`rustup.rs`).
2.  Clone the repository and build the project:
    ```sh
    cargo build --release
    ```
    This will create two executables in `./target/release/`: `log-data` and `graph-data`.

## How to Use

### Step 1: Start the Data Logger

Run the `log-data` binary, pointing it at your EMC-1's hostname or IP address. It will create a `db_file.db` file in the current directory and start logging. You should leave this process running in a terminal or as a background service.

```sh
./target/release/log-data --host <host>
```

You can see all options with `--help`:

```sh
./target/release/log-data --help
```

### Step 2: Generate a Graph

Once you have collected some data, you can run the `graph-data` utility. You must provide a start and end time to define the range of data you want to plot.

The time format is `"YYYY-MM-DD HH:MM:SS"`. Remember to quote the arguments to prevent your shell from splitting them.

**Example:**

```sh
./target/release/graph-data \
    --start-time "2025-09-24 20:00:00" \
    --end-time "2025-09-24 21:00:00"
```

This will create a `battery_graph.svg` file in the current directory.

You can see all options with `--help`:

```sh
./target/release/graph-data --help
```

