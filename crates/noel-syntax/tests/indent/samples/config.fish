# Fish shell sample.
function greet --description "Print a greeting"
    if test (count $argv) -gt 0
        for name in $argv
            switch $name
                case world
                    echo "Hello, $name!"
                case '*'
                    echo "Hi, $name"
            end
        end
    else
        echo "Hello!"
    end
end
