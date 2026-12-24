p='packages/storage/src/ledger.rs'
s=File.read(p)
mark='pub(super) mod event_registry;'
abort unless s.sub!(mark, "#[cfg(test)]\ntokio::task_local! { static REOFFER_PLAN_AB: bool; }\n" + mark)
a=s.index('    pub async fn pending_delivery_reoffers(')
b=s.index('    /// Audit a paused generation',a)
part=s[a...b]
mark='            let registered = GatedEventKind::DeliveryRegistered.name();'
sql=File.read(ARGV.fetch(0)).strip
abort unless part.sub!(mark, <<~RUST.gsub(/^/, '            ').chomp + "\n" + mark)
  #[cfg(test)]
  let runs = if REOFFER_PLAN_AB.try_with(|grouped| *grouped).unwrap_or(false) {
      r#"
  #{sql}
  "#
  } else {
      RUNS
  };
  #[cfg(not(test))]
  let runs = RUNS;
RUST
part.gsub!('query_as::<_, (String, i64)>(RUNS)', 'query_as::<_, (String, i64)>(runs)')
s[a...b]=part
File.write(p,s)
