# Two-space indentation from ruby-ts-mode.
module Demo
  class Series
    def sum(values)
      result = 0
      values.each do |value|
        if value.positive?
          result += value
        else
          warn "ignoring #{value}"
        end
      end
      result
    end
  end
end
