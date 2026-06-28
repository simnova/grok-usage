use anyhow::{Context, Result};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use clap::{Parser, Subcommand};
use comfy_table::{modifiers::UTF8_ROUND_CORNERS, presets::UTF8_FULL, Cell, Color, ContentArrangement, Table};
use regex::Regex;
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap},
    env, fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use walkdir::WalkDir;

#[derive(Parser)]
#[command(name = "grok-usage", version, about = "Grok-tailored usage & context reporting. Accurate peaks & growth for xAI Grok Build sessions. A focused, portable alternative/complement to ccusage.")]
struct Cli {
    #[command(subcommand)]
    command: Commands,

    /// Output as JSON instead of tables
    #[arg(long, global = true)]
    json: bool,

    /// Filter from this date (YYYY-MM-DD)
    #[arg(long, global = true)]
    since: Option<String>,

    /// Limit number of sessions considered (most recent first)
    #[arg(long, global = true, default_value = "100")]
    limit: usize,
}

#[derive(Subcommand)]
enum Commands {
    /// Per-session report (peak context, growth, models)
    Session {
        /// Sort by peak (default) or recent
        #[arg(long, value_enum, default_value = "peak")]
        sort: SortMode,
    },
    /// Daily aggregated report (peak context & growth per day)
    Daily,
    /// Actionable optimization insights (best for prompt/harness tuning)
    Insights {
        /// Show detailed per-session recommendations
        #[arg(long)]
        detailed: bool,
    },
    /// Compare two experiments/runs (e.g. control vs variant). Use --baseline and --current.
    Compare {
        #[arg(long)]
        baseline: Option<String>,
        #[arg(long)]
        current: Option<String>,
        /// Treat the values as dates (YYYY-MM-DD) or file paths to JSON
        #[arg(long, default_value = "date")]
        mode: String,
    },
    /// Generate a shareable optimization report (markdown or text)
    Report {
        #[arg(long)]
        since: Option<String>,
        #[arg(long, default_value = "md")]
        format: String,
    },
}

#[derive(clap::ValueEnum, Clone)]
enum SortMode {
    Peak,
    Recent,
}

#[derive(Debug, Clone, Serialize)]
struct SessionStat {
    session_id: String,
    path: String,
    peak_context: u64,
    final_context: u64,
    growth: u64,
    num_snapshots: usize,
    models: Vec<String>,
    last_activity: String,
    /// Estimated cost using peak context as proxy (rough, model-dependent)
    estimated_cost_peak: f64,
    /// Estimated cost using growth as proxy
    estimated_cost_growth: f64,
}

#[derive(Debug, Serialize)]
struct DailyStat {
    date: String,
    peak_context: u64,   // max peak among sessions active that day
    total_growth: u64,   // sum of growth attributed to updates on that day
    sessions: usize,
    models: Vec<String>,
    /// Rough estimated cost for the day's peak context (using dominant model)
    estimated_cost: f64,
}

fn default_grok_sessions_root() -> PathBuf {
    if let Ok(dir) = env::var("GROK_DATA_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Ok(home) = env::var("GROK_HOME") {
        let p = PathBuf::from(home).join("sessions");
        if p.exists() {
            return p;
        }
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join(".grok")
        .join("sessions")
}

fn discover_sessions(root: &Path, limit: usize) -> Vec<PathBuf> {
    let mut dirs: Vec<(PathBuf, std::time::SystemTime)> = WalkDir::new(root)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_dir())
        .filter_map(|e| {
            let updates = e.path().join("updates.jsonl");
            if updates.exists() {
                let mtime = fs::metadata(&updates).ok()?.modified().ok()?;
                Some((e.path().to_path_buf(), mtime))
            } else {
                None
            }
        })
        .collect();

    dirs.sort_by(|a, b| b.1.cmp(&a.1)); // newest first
    dirs.into_iter().take(limit).map(|(p, _)| p).collect()
}

fn parse_total_tokens_line(line: &str) -> Option<(u64, Option<String>, Option<i64>)> {
    // Fast path for the known shapes in Grok updates.jsonl
    if !line.contains("totalTokens") {
        return None;
    }

    // Extract the number after totalTokens
    let re_total = Regex::new(r#""totalTokens"\s*:\s*(\d+)"#).unwrap();
    let total = re_total.captures(line)?.get(1)?.as_str().parse::<u64>().ok()?;

    let mut model = None;
    if let Some(m) = Regex::new(r#""modelId"\s*:\s*"([^"]+)""#).unwrap().captures(line) {
        model = Some(m.get(1)?.as_str().to_string());
    } else if let Some(m) = Regex::new(r#""model_id"\s*:\s*"([^"]+)""#).unwrap().captures(line) {
        model = Some(m.get(1)?.as_str().to_string());
    }

    let mut ts_ms: Option<i64> = None;
    if let Some(m) = Regex::new(r#""agentTimestampMs"\s*:\s*(\d+)"#).unwrap().captures(line) {
        ts_ms = m.get(1)?.as_str().parse::<i64>().ok();
    } else if let Some(m) = Regex::new(r#""timestamp"\s*:\s*(\d+)"#).unwrap().captures(line) {
        // sometimes unix seconds
        if let Ok(sec) = m.get(1)?.as_str().parse::<i64>() {
            ts_ms = Some(sec * 1000);
        }
    }

    Some((total, model, ts_ms))
}

fn load_session(path: &Path) -> Option<SessionStat> {
    let updates = path.join("updates.jsonl");
    let content = fs::read_to_string(&updates).ok()?;

    let mut totals: Vec<(i64, u64, String)> = vec![];
    let mut models = std::collections::HashSet::new();

    for line in content.lines() {
        if let Some((tot, model, ts_ms)) = parse_total_tokens_line(line) {
            let ts = ts_ms.unwrap_or(0);
            let model = model.unwrap_or_else(|| "grok-build".to_string());
            models.insert(model.clone());
            totals.push((ts, tot, model));
        }
    }

    if totals.is_empty() {
        return None;
    }

    // Sort by timestamp
    totals.sort_by_key(|t| t.0);

    let peak = totals.iter().map(|t| t.1).max().unwrap_or(0);
    let first = totals.first().map(|t| t.1).unwrap_or(0);
    let last = totals.last().map(|t| t.1).unwrap_or(0);
    let growth = last.saturating_sub(first);

    // Collect unique models seen
    let models: Vec<String> = models.into_iter().collect();

    // Last activity
    let last_ts = totals.last().map(|t| t.0).unwrap_or(0);
    let last_activity = if last_ts > 0 {
        let dt = DateTime::<Utc>::from_timestamp_millis(last_ts).unwrap_or_default();
        dt.to_rfc3339()
    } else {
        "unknown".to_string()
    };

    let session_id = path.file_name()?.to_string_lossy().to_string();

    let primary_model = models.first().cloned().unwrap_or_else(|| "grok-build".to_string());
    let est_peak = format_cost(peak, &primary_model);
    let est_growth = format_cost(growth, &primary_model);

    Some(SessionStat {
        session_id,
        path: path.display().to_string(),
        peak_context: peak,
        final_context: last,
        growth,
        num_snapshots: totals.len(),
        models,
        last_activity,
        estimated_cost_peak: est_peak,
        estimated_cost_growth: est_growth,
    })
}

fn parse_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

fn filter_by_since(stats: Vec<SessionStat>, since: Option<&str>) -> Vec<SessionStat> {
    let since_date = since.and_then(parse_date);
    if since_date.is_none() {
        return stats;
    }
    let since = since_date.unwrap();

    stats
        .into_iter()
        .filter(|s| {
            // Try to parse last_activity
            if let Ok(dt) = DateTime::parse_from_rfc3339(&s.last_activity) {
                dt.date_naive() >= since
            } else {
                true
            }
        })
        .collect()
}

fn daily_aggregate(stats: &[SessionStat]) -> Vec<DailyStat> {
    let mut by_date: BTreeMap<String, Vec<&SessionStat>> = BTreeMap::new();

    for s in stats {
        if let Ok(dt) = DateTime::parse_from_rfc3339(&s.last_activity) {
            let day = dt.format("%Y-%m-%d").to_string();
            by_date.entry(day).or_default().push(s);
        }
    }

    let mut result = vec![];
    for (date, sessions) in by_date {
        let peak_context = sessions.iter().map(|s| s.peak_context).max().unwrap_or(0);
        let total_growth: u64 = sessions.iter().map(|s| s.growth).sum();
        let mut models = std::collections::HashSet::new();
        for s in &sessions {
            for m in &s.models {
                models.insert(m.clone());
            }
        }
        // Rough cost using the day's peak context (conservative)
        let dominant_model = sessions.iter()
            .flat_map(|s| &s.models)
            .next()
            .cloned()
            .unwrap_or_else(|| "grok-build".to_string());
        let estimated_cost = format_cost(peak_context, &dominant_model);

        result.push(DailyStat {
            date,
            peak_context,
            total_growth,
            sessions: sessions.len(),
            models: models.into_iter().collect(),
            estimated_cost,
        });
    }
    result
}

fn format_cost(tokens: u64, model: &str) -> f64 {
    // Very rough placeholder pricing (millions of tokens)
    // DeepSeek flash is extremely cheap. grok-build / composer higher.
    let rate_per_m = match model {
        m if m.contains("flash") => 0.15,
        m if m.contains("pro") => 0.90,
        m if m.contains("grok-build") || m.contains("composer") => 2.50,
        _ => 1.0,
    };
    (tokens as f64 / 1_000_000.0) * rate_per_m
}

fn print_table_sessions(stats: &[SessionStat], json: bool) {
    if json {
        println!("{}", serde_json::to_string_pretty(stats).unwrap());
        return;
    }

    let mut table = Table::new();
    table
        .load_preset(UTF8_FULL)
        .apply_modifier(UTF8_ROUND_CORNERS)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(vec![
            "Session", "Peak Context", "Growth", "Est. Cost (peak)", "Snapshots", "Models", "Last Activity",
        ]);

    for s in stats.iter().take(30) {
        let models = s.models.join(", ");
        table.add_row(vec![
            Cell::new(&s.session_id[..s.session_id.len().min(25)]),
            Cell::new(s.peak_context.to_string()).fg(Color::Green),
            Cell::new(s.growth.to_string()).fg(if s.growth > 100_000 { Color::Red } else { Color::White }),
            Cell::new(format!("${:.4}", s.estimated_cost_peak)),
            Cell::new(s.num_snapshots.to_string()),
            Cell::new(models),
            Cell::new(&s.last_activity[..19]),
        ]);
    }
    println!("{table}");
}

fn print_table_daily(dailies: &[DailyStat], json: bool) {
    if json {
        println!("{}", serde_json::to_string_pretty(dailies).unwrap());
        return;
    }

    let mut table = Table::new();
    table
        .load_preset(UTF8_FULL)
        .apply_modifier(UTF8_ROUND_CORNERS)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(vec!["Date", "Peak Context (day)", "Total Growth", "Est. Cost", "Sessions", "Models Active"]);

    for d in dailies {
        let models = d.models.join(", ");
        table.add_row(vec![
            Cell::new(&d.date),
            Cell::new(d.peak_context.to_string()).fg(Color::Green),
            Cell::new(d.total_growth.to_string()),
            Cell::new(format!("${:.4}", d.estimated_cost)),
            Cell::new(d.sessions.to_string()),
            Cell::new(models),
        ]);
    }
    println!("{table}");
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    let root = default_grok_sessions_root();
    if !root.exists() {
        eprintln!("No Grok sessions found at {}", root.display());
        eprintln!("Set GROK_DATA_DIR or GROK_HOME env var.");
        std::process::exit(1);
    }

    let session_dirs = discover_sessions(&root, cli.limit);
    let mut stats: Vec<SessionStat> = session_dirs
        .iter()
        .filter_map(|p| load_session(p))
        .collect();

    // Apply since filter if provided
    if let Some(s) = &cli.since {
        stats = filter_by_since(stats, Some(s));
    }

    // Sort for session view (default peak desc)
    match &cli.command {
        Commands::Session { sort } => {
            match sort {
                SortMode::Peak => stats.sort_by_key(|s| std::cmp::Reverse(s.peak_context)),
                SortMode::Recent => stats.sort_by(|a, b| b.last_activity.cmp(&a.last_activity)),
            }
            print_table_sessions(&stats, cli.json);
        }
        Commands::Daily => {
            let dailies = daily_aggregate(&stats);
            print_table_daily(&dailies, cli.json);
        }
        Commands::Insights { detailed } => {
            let dailies = daily_aggregate(&stats);
            print_insights(&stats, &dailies, cli.json, *detailed);
        }
        Commands::Compare { baseline, current, mode } => {
            print_compare(&stats, baseline.as_deref(), current.as_deref(), mode, cli.json);
        }
        Commands::Report { since, format } => {
            let dailies = daily_aggregate(&stats);
            print_report(&stats, &dailies, since.as_deref(), format, cli.json);
        }
    }

    Ok(())
}

fn print_insights(stats: &[SessionStat], dailies: &[DailyStat], json: bool, detailed: bool) {
    if json {
        let insights = serde_json::json!({
            "summary": {
                "total_sessions": stats.len(),
                "max_peak": stats.iter().map(|s| s.peak_context).max().unwrap_or(0),
                "total_growth": stats.iter().map(|s| s.growth).sum::<u64>(),
                "dominant_model": stats.iter().flat_map(|s| &s.models).next().cloned().unwrap_or_default(),
            },
            "high_context_sessions": stats.iter().filter(|s| s.peak_context > 200_000).count(),
            "sessions": if detailed { Some(stats) } else { None },
            "daily": dailies,
        });
        println!("{}", serde_json::to_string_pretty(&insights).unwrap());
        return;
    }

    println!("Grok Usage Optimization Insights");
    println!("Sessions analyzed: {}", stats.len());
    let max_peak = stats.iter().map(|s| s.peak_context).max().unwrap_or(0);
    let total_growth: u64 = stats.iter().map(|s| s.growth).sum();
    println!("Highest peak context seen: {}", max_peak);
    println!("Total context growth across sessions: {}", total_growth);

    let high = stats.iter().filter(|s| s.peak_context > 200_000).count();
    if high > 0 {
        println!("\n⚠️  {} session(s) exceeded 200k peak context — strong candidate for prompt/harness compression.", high);
    }

    if detailed {
        println!("\nTop high-context sessions:");
        let mut sorted = stats.to_vec();
        sorted.sort_by_key(|s| std::cmp::Reverse(s.peak_context));
        for s in sorted.iter().take(5) {
            println!("  {}  peak={}  growth={}  model={:?}", 
                &s.session_id[..s.session_id.len().min(20)], 
                s.peak_context, s.growth, s.models);
        }
    }

    println!("\nSuggestions:");
    println!("- Focus first on the sessions with highest peak_context.");
    println!("- Look for high growth + high num_snapshots (looping or verbose tool output).");
    println!("- Try more structured markdown, explicit summarization steps, or tighter sub-agent scoping.");
    println!("- Re-run after changes and compare peak/growth with the same --since window.");
}

fn print_compare(stats: &[SessionStat], baseline: Option<&str>, current: Option<&str>, mode: &str, json: bool) {
    // Simple implementation: filter by two "since" labels or assume recent split
    let mut b_stats: Vec<&SessionStat> = stats.iter().collect();
    let mut c_stats: Vec<&SessionStat> = stats.iter().collect();

    // For demo, if baseline/current are dates, we re-filter using the loaded (already limited) stats
    // In real use, user can run twice with different since and pipe, or we accept two files.
    if let (Some(b), Some(c)) = (baseline, current) {
        // naive split by string match on date/activity for now
        b_stats = stats.iter().filter(|s| s.last_activity.contains(b)).collect();
        c_stats = stats.iter().filter(|s| s.last_activity.contains(c)).collect();
    }

    let b_peak = b_stats.iter().map(|s| s.peak_context).max().unwrap_or(0);
    let c_peak = c_stats.iter().map(|s| s.peak_context).max().unwrap_or(0);
    let b_growth: u64 = b_stats.iter().map(|s| s.growth).sum();
    let c_growth: u64 = c_stats.iter().map(|s| s.growth).sum();

    if json {
        println!("{}", serde_json::json!({
            "baseline": {"sessions": b_stats.len(), "max_peak": b_peak, "total_growth": b_growth},
            "current": {"sessions": c_stats.len(), "max_peak": c_peak, "total_growth": c_growth},
            "delta_peak": c_peak as i64 - b_peak as i64,
            "delta_growth": c_growth as i64 - b_growth as i64,
        }));
        return;
    }

    println!("Comparison");
    println!("Baseline: {} sessions | max peak {} | total growth {}", b_stats.len(), b_peak, b_growth);
    println!("Current : {} sessions | max peak {} | total growth {}", c_stats.len(), c_peak, c_growth);
    println!("Delta   : peak {} | growth {}", c_peak as i64 - b_peak as i64, c_growth as i64 - b_growth as i64);

    if c_peak < b_peak {
        println!("\n✅ Improvement in peak context!");
    } else {
        println!("\n⚠️  Peak context increased or stayed the same.");
    }
}

fn print_report(stats: &[SessionStat], dailies: &[DailyStat], since: Option<&str>, format: &str, json: bool) {
    if json {
        let report = serde_json::json!({
            "report_for": since,
            "summary": {
                "sessions": stats.len(),
                "max_peak": stats.iter().map(|s| s.peak_context).max().unwrap_or(0),
            },
            "daily": dailies
        });
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
        return;
    }

    if format == "md" || format == "markdown" {
        println!("# Grok Build Optimization Report\n");
        if let Some(s) = since {
            println!("**Period**: since {}\n", s);
        }
        println!("- Sessions analyzed: {}", stats.len());
        let max_p = stats.iter().map(|s| s.peak_context).max().unwrap_or(0);
        println!("- Highest peak context: {}", max_p);
        println!("- Total growth: {}", stats.iter().map(|s| s.growth).sum::<u64>());
        println!("\n## Key Sessions (highest peak)");
        let mut sorted = stats.to_vec();
        sorted.sort_by_key(|s| std::cmp::Reverse(s.peak_context));
        for s in sorted.iter().take(5) {
            println!("- `{}` — peak {} (growth {})", &s.session_id, s.peak_context, s.growth);
        }
        println!("\n## Recommendations");
        println!("See `grok-usage insights` or load the optimizer skill for detailed suggestions.");
        return;
    }

    // default text
    println!("Optimization Report");
    println!("Sessions: {}, Max peak: {}", stats.len(), stats.iter().map(|s| s.peak_context).max().unwrap_or(0));
}
