;; Delimiters surround distinct Ruby ranges, sometimes in one HTML attribute.
["<%" "<%=" "<%==" "<%-" "<%_" "<%~" "<%|" "<%|=" "<%|=="
  "%>" "-%>" "_%>" "=%>"] @r1.font-lock-preprocessor-face
(comment_directive) @r2.font-lock-comment-face
