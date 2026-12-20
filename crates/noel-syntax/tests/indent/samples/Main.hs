{-# LANGUAGE OverloadedStrings #-}

module Main
  ( main,
    Tree (..),
  )
where

data Tree a
  = Leaf a
  | Branch (Tree a) (Tree a)
  deriving (Eq, Show)

render ::
  (Show a) =>
  -- | Tree to format
  Tree a ->
  String
render tree =
  case tree of
    Leaf x ->
      show x
    Branch l r ->
      let left = render l
          right = render r
       in left <> ", " <> right
  where
    wrap s = "(" <> s <> ")"

main :: IO ()
main = do
  let sample = Branch (Leaf (1 :: Int)) (Leaf 2)
  if True
    then putStrLn (render sample)
    else pure ()
