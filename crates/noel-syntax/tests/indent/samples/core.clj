(ns demo.core
  (:require [clojure.string :as str]
            [clojure.set :as set]))

(defn greet
  "Format a greeting for a user."
  [name opts]
  (let [prefix (or (:prefix opts) "Hello")
        items  [prefix
                (str/trim name)]]
    (if (seq name)
      (str/join " "
                items)
      (cond-> {:status :empty}
        (:strict? opts)
        (assoc :error true)))))

(defn combine
  [xs]
  (->> xs
       (filter pos?)
       (map inc)))
