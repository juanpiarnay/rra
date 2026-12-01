module Helper
  def self.fmt(x)
    x > 0 ? "+#{x}" : x.to_s
  end
end
