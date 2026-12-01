require_relative "helper"
require "json"

class Report
  def render(items)
    items.map { |i| Helper.fmt(i) if i }.compact
  end
end
