; noel: the brackets are plain tokens, and a message in angle brackets
; and an empty list close as the others do.
(message_value) @indent.begin
(message_value ["}" ">"] @indent.branch)

(scalar_list) @indent.begin
(scalar_list "]" @indent.branch)
(message_list) @indent.begin
(message_list "]" @indent.branch)
