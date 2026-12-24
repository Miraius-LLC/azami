require "open3"

binary = ARGV.fetch(0)
test_name = "workers::tests::measure_cancellation_during_reoffer_scan"
pairs = Array.new(2) { ["warm", "AB"] } +
        Array.new(8) { ["AA", "AA"] } +
        Array.new(16) { |i| ["AB", i.even? ? "AB" : "BA"] }
puts "phase\tpair\tposition\tarm\tmicroseconds\tscan_phase"
pairs.each_with_index do |(phase, order), pair|
  order.each_char.with_index do |arm, position|
    output, status = Open3.capture2e({ "AZAMI_RECOVERY_ARM" => arm }, binary, "--exact", test_name, "--nocapture")
    sample = output.match(/^CONTENTION ([AB]) (\d+) ([12])$/)
    abort output unless status.success? && sample && sample[1] == arm
    puts [phase, pair, position, *sample.captures].join("\t")
  end
end
