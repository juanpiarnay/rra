# encoding: utf-8
# Batch-oracle driver for Ruby's standard library Shellwords.
require "json"
require "shellwords"
$stdout.sync = false
STDIN.each_line do |line|
  r = JSON.parse(line)
  a = r["args"]
  begin
    ok = case r["fn"]
         when "shellsplit" then Shellwords.shellsplit(a[0])
         when "shellescape" then Shellwords.shellescape(a[0])
         when "shelljoin" then Shellwords.shelljoin(a[0])
         else raise NoMethodError, "unknown fn: #{r["fn"]}"
         end
    STDOUT.write(JSON.generate({ "id" => r["id"], "ok" => ok }), "\n")
  rescue => e
    STDOUT.write(JSON.generate({ "id" => r["id"], "error" => "#{e.class}: #{e.message}" }), "\n")
  end
end
