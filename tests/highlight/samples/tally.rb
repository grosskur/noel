# Aggregate scores by user.
module Stats
  class Tally < Hash
    LIMIT = 10
    attr_reader :name

    def initialize(name, limit: LIMIT)
      @name = name
      @limit = limit
    end

    def add(items)
      items.each do |key, score|
        next if score.nil?
        self[key] = (self[key] || 0) + score
      end
      puts "#{@name}: #{size}" if size > @limit
    rescue ArgumentError => e
      warn e.message
    end

    def self.empty?
      false
    end
  end
end
