-module(server).

-export([start/1, handle/2]).

-record(state, {
    count = 0 :: non_neg_integer(),
    name :: binary()
}).

-type reply() ::
    {ok, non_neg_integer()}
    | {error, term()}.

-spec handle(term(), #state{}) -> reply().
handle(ping, #state{count = N}) when
    N >= 0
->
    case N of
        0 ->
            {ok, 1};
        _ ->
            {ok, N + 1}
    end;
handle(Other, _State) ->
    try
        {error, Other}
    after
        ok
    end.

start(Name) ->
    #state{
        count = 0,
        name = Name
    }.
