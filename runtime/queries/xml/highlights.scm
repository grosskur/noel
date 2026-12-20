;; XML and SVG documents.
(Comment) @r1.font-lock-comment-face

;; XML declaration and processing instructions.
(XMLDecl "xml" @r1.font-lock-keyword-face)
["version" "encoding" "standalone"] @r2.font-lock-variable-name-face
(EncName) @r2.font-lock-string-face
(VersionNum) @r2.font-lock-number-face
["yes" "no"] @r2.font-lock-constant-face
(PI (PITarget) @r1.font-lock-preprocessor-face)
(XmlModelPI "xml-model" @r1.font-lock-preprocessor-face)
(StyleSheetPI "xml-stylesheet" @r1.font-lock-preprocessor-face)
(PseudoAtt (Name) @r2.font-lock-variable-name-face)
(PseudoAtt (PseudoAttValue) @r2.font-lock-string-face)

;; DOCTYPE and internal DTD declarations.
(doctypedecl "DOCTYPE" @r1.font-lock-keyword-face)
(doctypedecl (Name) @r2.font-lock-type-face)
(elementdecl "ELEMENT" @r1.font-lock-keyword-face (Name) @r2.font-lock-function-name-face)
(AttlistDecl "ATTLIST" @r1.font-lock-keyword-face (Name) @r2.font-lock-function-name-face)
(AttDef (Name) @r2.font-lock-variable-name-face)
[(StringType) (TokenizedType)] @r2.font-lock-type-face
(NotationType "NOTATION" @r2.font-lock-type-face)
["#REQUIRED" "#IMPLIED" "#FIXED" "#PCDATA"] @r2.font-lock-builtin-face
["EMPTY" "ANY" "PUBLIC" "SYSTEM" "NDATA" "ENTITY" "NOTATION"] @r1.font-lock-keyword-face
(GEDecl (Name) @r2.font-lock-constant-face)
(PEDecl (Name) @r2.font-lock-constant-face)
(NotationDecl (Name) @r2.font-lock-constant-face)
[(EntityValue) (PubidLiteral) (SystemLiteral)] @r2.font-lock-string-face

;; Tags, attributes, entity references, and CDATA.
(STag (Name) @r2.font-lock-function-name-face)
(ETag (Name) @r2.font-lock-function-name-face)
(EmptyElemTag (Name) @r2.font-lock-function-name-face)
(Attribute (Name) @r2.font-lock-variable-name-face)
(Attribute (AttValue) @r3.font-lock-string-face)
[(EntityRef) (CharRef) (PEReference)] @r2.font-lock-constant-face
(CDSect
  (CDStart) @r1.font-lock-preprocessor-face
  (CData) @r3.font-lock-string-face
  "]]>" @r1.font-lock-preprocessor-face)
