use v5.36;
use Test2::V0;

use JSON::PP ();
use Scalar::Util qw(weaken);
use Perldantic::Arguments;
use Perldantic::FFI;
use Perldantic::Error;

sub compile ($schema, $config = undef) { Perldantic::FFI::Validator->new($schema, $config) }
sub serializer ($schema) { Perldantic::FFI::Serializer->new($schema) }

sub function_schema ($kind, $function, %args) {
    my $info = delete $args{info};
    return {
        type     => "function-$kind",
        function => {type => $info ? 'with-info' : 'no-info', function => $function},
        ($kind eq 'plain' ? () : (schema => delete $args{schema} // {type => 'int'})),
        %args,
    };
}

sub double ($value) { $value * 2 }

subtest 'before, after and plain validators' => sub {
    is compile(function_schema(before => \&double))->validate(21), 42;
    my $upper = compile(function_schema(plain => sub ($value) { uc $value }));
    is $upper->validate('abc'), 'ABC';
    my $after = compile(function_schema(after => sub ($value) { $value + 1 }));
    is $after->validate('41'), 42, 'the inner schema runs first';
};

subtest 'string exceptions are value errors' => sub {
    my $even = compile(function_schema(after => sub ($value) {
        die "must be even\n" if $value % 2;
        return $value;
    }));
    is $even->validate(4), 4;
    my $e = dies { $even->validate('3') };
    isa_ok $e, 'Perldantic::ValidationError';
    is $e->errors->[0]{type}, 'value_error';
    is $e->errors->[0]{msg}, 'Value error, must be even';
    is $e->errors->[0]{input}, '3', 'the error points at the original input';

    my $where = compile(function_schema(plain => sub ($value) { die 'bad value' }));
    $e = dies { $where->validate(1) };
    is $e->errors->[0]{msg}, 'Value error, bad value', 'the location Perl adds is dropped';
};

subtest 'pydantic errors raised from Perl' => sub {
    my $custom = compile(function_schema(plain => sub ($value) {
        Perldantic::CustomError->throw(type => 'my_error', message => 'bad {thing}', context => {thing => $value});
    }));
    my $e = dies { $custom->validate(1) };
    is [$e->errors->[0]{type}, $e->errors->[0]{msg}, $e->errors->[0]{ctx}], ['my_error', 'bad 1', {thing => 1}];

    my $known = compile(function_schema(plain => sub ($value) {
        Perldantic::KnownError->throw(type => 'greater_than', context => {gt => 5});
    }));
    $e = dies { $known->validate(1) };
    is $e->errors->[0]{msg}, 'Input should be greater than 5';

    my $omit = compile({
        type         => 'list',
        items_schema => function_schema(plain => sub ($value) {
            Perldantic::Omit->throw if $value == 2;
            return $value;
        }),
    });
    is $omit->validate([1, 2, 3]), [1, 3];

    my $default = compile({
        type   => 'typed-dict',
        fields => {a => {
            type   => 'typed-dict-field',
            schema => {
                type    => 'default',
                default => 7,
                schema  => function_schema(plain => sub ($value) { Perldantic::UseDefault->throw }),
            },
        }},
    });
    is $default->validate({a => 1}), {a => 7};
};

package Test::Kaput { sub new ($class) { bless {}, $class } }

package main;

subtest 'other exceptions pass through unchanged' => sub {
    my $object = Test::Kaput->new;
    my $v = compile(function_schema(plain => sub ($value) { die $object }));
    my $e = dies { $v->validate(1) };
    ref_is $e, $object, 'the very same object';
    $e = dies { $v->validate(1) };
    ref_is $e, $object, 'again';
};

subtest 'wrap validators get a handler' => sub {
    my $fallback = compile(function_schema(wrap => sub ($value, $handler) {
        my $out = eval { $handler->($value) };
        return $out // -1;
    }));
    is $fallback->validate('5'), 5;
    is $fallback->validate('x'), -1;

    my $located = compile(function_schema(wrap => sub ($value, $handler) { $handler->($value, 'here') }));
    my $e = dies { $located->validate('x') };
    isa_ok $e, 'Perldantic::ValidationError';
    is $e->errors->[0]{loc}, ['here'];
    is $e->errors->[0]{type}, 'int_parsing';

    my $seen;
    my $reraise = compile(function_schema(wrap => sub ($value, $handler) {
        my $out = eval { $handler->($value) };
        $seen = $@;
        die $@ if $@;
        return $out;
    }));
    $e = dies { $reraise->validate('x') };
    isa_ok $seen, 'Perldantic::ValidationError';
    is $seen->title, 'ValidatorCallable';
    is $e->errors->[0]{type}, 'int_parsing', 're-raised handler errors are reported as they were';
};

subtest 'info' => sub {
    my $info;
    my $v = compile({
        type   => 'typed-dict',
        fields => Perldantic::Wire::ordered(
            a => {type => 'typed-dict-field', schema => {type => 'int'}},
            b => {type => 'typed-dict-field', schema => function_schema(
                after => sub ($value, $i) { $info = $i; $value }, info => 1, schema => {type => 'str'})},
        ),
    });
    is $v->validate({a => 1, b => 'x'}, {context => {c => 1}}), {a => 1, b => 'x'};
    isa_ok $info, 'Perldantic::ValidationInfo';
    is $info->field_name, 'b';
    is $info->data, {a => 1};
    is $info->context, {c => 1};
    is $info->mode, 'perl';
    is $info->config, undef;
};

subtest 'serializer functions' => sub {
    my $ten = serializer({type => 'int', serialization => {type => 'function-plain', function => sub ($v) { $v * 10 }}});
    is $ten->to_perl(1), 10;
    is $ten->to_json(2), '20';

    my $info;
    my $described = serializer({
        type          => 'int',
        serialization => {type => 'function-plain', info_arg => !!1, function => sub ($v, $i) { $info = $i; "$v" }},
    });
    is $described->to_json(3, {context => {a => 1}}), '"3"';
    isa_ok $info, 'Perldantic::SerializationInfo';
    is $info->mode, 'json';
    is $info->context, {a => 1};
    ok !$info->exclude_undef;
    ok $info->mode_is_json;

    # every option of the call, in Perl's words
    is $described->to_perl(4, {by_alias => 1, exclude_unset => 1, exclude_defaults => 1, exclude_none => 1}), '4';
    is $info->mode, 'perl', "the core's python mode is Perl's";
    ok !$info->mode_is_json;
    ok $info->by_alias && $info->exclude_unset && $info->exclude_defaults && $info->exclude_undef;
    ok !$info->serialize_as_any;
    ok !$info->round_trip && !$info->exclude_computed_fields, 'options Perldantic does not take';
    is [$info->include, $info->exclude, $info->field_name], [undef, undef, undef], 'not a field, nothing filtered';

    my $wrap = serializer({
        type          => 'int',
        serialization => {type => 'function-wrap', function => sub ($v, $handler) { $handler->($v) + 1 }},
    });
    is $wrap->to_perl(1), 2;

    # serialization errors a function raises keep their kind
    for my $type (undef, 'PydanticSerializationUnexpectedValue') {
        my $refuses = serializer({type => 'int', serialization => {type => 'function-plain', function => sub ($v) {
            Perldantic::SerializationError->throw(message => 'not this one', defined $type ? (type => $type) : ());
        }}});
        my $e = dies { $refuses->to_perl(1, {warnings => 'error'}) };
        isa_ok $e, ['Perldantic::SerializationError'];
        like $e->message, qr/not this one/;
    }

    my $boom = serializer({type => 'int', serialization => {type => 'function-plain', function => sub ($v) { die "nope\n" }}});
    my $e = dies { $boom->to_perl(1) };
    isa_ok $e, 'Perldantic::SerializationError';
    like $e->message, qr/\AError calling function `__ANON__`: /;
};

subtest 'computed fields' => sub {
    my $shout = serializer({
        type   => 'typed-dict',
        fields => {name => {type => 'typed-dict-field', schema => {type => 'str'}}},
        computed_fields => [{
            type          => 'computed-field',
            property_name => 'loud',
            return_schema => {type => 'str'},
            function      => sub ($model, $name) { uc($model->{name}) . "!($name)" },
        }],
    });
    is $shout->to_perl({name => 'ada'}), {name => 'ada', loud => 'ADA!(loud)'};
    my $object = Test::Kaput->new;
    my $broken = serializer({
        type   => 'typed-dict',
        fields => {},
        computed_fields => [{type => 'computed-field', property_name => 'x', return_schema => {type => 'int'},
            function => sub ($model, $name) { die $object }}],
    });
    ref_is dies { $broken->to_perl({}) }, $object, 'the exception of a getter reaches the caller unchanged';
    my $e = dies { $broken->to_json({}) };
    isa_ok $e, 'Perldantic::SerializationError';
    is $e->message, "Error serializing to JSON: $object", 'as text while writing JSON, as in pydantic';
};

subtest 'default factories' => sub {
    # an ERP order line: a fresh list of tags each time, a total computed from what was validated
    my $line = compile({
        type   => 'typed-dict',
        fields => {
            qty   => {type => 'typed-dict-field', schema => {type => 'int'}},
            price => {type => 'typed-dict-field', schema => {type => 'int'}},
            total => {type => 'typed-dict-field', schema => {type => 'default', schema => {type => 'int'},
                default_factory => sub ($data) { $data->{qty} * $data->{price} },
                default_factory_takes_data => !!1}},
            tags => {type => 'typed-dict-field', schema => {type => 'default',
                schema => {type => 'list', items_schema => {type => 'str'}}, default_factory => sub { [] }}},
        },
    });
    my $first = $line->validate({qty => 2, price => '5'});
    is $first, {qty => 2, price => 5, total => 10, tags => []};
    my $second = $line->validate({qty => 1, price => 3, total => 4});
    is $second->{total}, 4, 'given values win';
    push $first->{tags}->@*, 'rush';
    is $second->{tags}, [], 'each default is a new list';

    my $e = dies { $line->validate({qty => 'x', price => 5}) };
    isa_ok $e, 'Perldantic::ValidationError';
    is [map { $_->{type} } $e->errors->@*], [qw(int_parsing default_factory_not_called)],
        'a factory taking data is not called after an error';

    my $object = Test::Kaput->new;
    my $broken = compile({type => 'typed-dict', fields => {x => {type => 'typed-dict-field',
        schema => {type => 'default', schema => {type => 'int'}, default_factory => sub { die $object }}}}});
    ref_is dies { $broken->validate({}) }, $object, 'what a factory raises reaches the caller';
};

subtest 'fields left out by serialization_exclude_if' => sub {
    # a bug tracker leaves an empty assignee and a closed ticket's due date out of its output
    my $ticket = serializer({
        type   => 'typed-dict',
        fields => {
            title    => {type => 'typed-dict-field', schema => {type => 'str'}},
            assignee => {type => 'typed-dict-field', schema => {type => 'str'},
                serialization_exclude_if => sub ($who) { $who eq '' }},
            due => {type => 'typed-dict-field', schema => {type => 'int'},
                serialization_exclude_if => sub ($due) { $due < 0 }},
        },
    });
    is $ticket->to_perl({title => 'Crash', assignee => 'ada', due => 3}),
        {title => 'Crash', assignee => 'ada', due => 3};
    is $ticket->to_perl({title => 'Crash', assignee => '', due => -1}), {title => 'Crash'};
    is JSON::PP::decode_json($ticket->to_json({title => 'Crash', assignee => '', due => 3})),
        {title => 'Crash', due => 3}, 'to JSON as well';

    my $object = Test::Kaput->new;
    my $broken = serializer({type => 'typed-dict', fields => {x => {type => 'typed-dict-field',
        schema => {type => 'int'}, serialization_exclude_if => sub ($x) { die $object }}}});
    ref_is dies { $broken->to_perl({x => 1}) }, $object, 'what the function raises reaches the caller';
    my $counted = serializer({type => 'typed-dict', fields => {x => {type => 'typed-dict-field',
        schema => {type => 'int'}, serialization_exclude_if => sub ($x) { 1 }}}});
    my $e = dies { $counted->to_perl({x => 1}) };
    isa_ok $e, 'Perldantic::UsageError';
    is $e->message, q{'int' object is not an instance of 'bool'}, 'a boolean, as in pydantic';
};

subtest 'handlers only work while their function runs' => sub {
    my $kept;
    my $v = compile(function_schema(wrap => sub ($value, $handler) { $kept = $handler; $handler->($value) }));
    is $v->validate('7'), 7;
    my $e = dies { $kept->(1) };
    isa_ok $e, 'Perldantic::UsageError';
    is $e->message, 'A handler can only be called while its function runs';

    my $items = serializer({
        type          => 'list',
        items_schema  => {type => 'int'},
        serialization => {
            type     => 'function-wrap',
            schema   => {type => 'int'},
            function => sub ($list, $handler) {
                my @out;
                for my $i (0 .. $#$list) {
                    my $item = eval { $handler->($list->[$i], $i) };
                    push @out, $item // ref $@;
                }
                return \@out;
            },
        },
    });
    is $items->to_perl([1, 2, 3], {exclude => [1]}), [1, 'Perldantic::Omit', 3],
        'items filtered out by index raise Perldantic::Omit';
};

subtest 'called functions' => sub {
    my $schema = sub ($function) {
        return {type => 'call', function => $function, arguments_schema => {type => 'arguments', arguments_schema => [
            {name => 'a', mode => 'positional_only', schema => {type => 'int'}},
            {name => 'scale', mode => 'keyword_only', schema => {type => 'default', schema => {type => 'int'}, default => 1}},
        ]}, return_schema => {type => 'int', lt => 100}};
    };
    my @got;
    my $v = Perldantic::FFI::Validator->new($schema->(sub (@args) { @got = @args; my %named = @args[1 .. $#args]; $args[0] * $named{scale} }));
    is $v->validate(['7']), 7, 'the result';
    is \@got, [7, scale => 1], 'positional arguments, then named ones as pairs';
    is $v->validate(Perldantic::Arguments->new(args => [2], kwargs => {scale => '3'})), 6;
    my $e = dies { $v->validate(Perldantic::Arguments->new(args => [20], kwargs => {scale => 10})) };
    is [map { [$_->{type}, $_->{loc}] } @{$e->errors}], [['less_than', ['return']]], 'the result is validated';

    my $dying = Perldantic::FFI::Validator->new($schema->(sub (@) { die "no luck\n" }));
    $e = dies { $dying->validate([1]) };
    is $e, "no luck\n", 'what the function raises reaches the caller as it is';
    my $object = bless {}, 'Test::Kaput';
    my $raising = Perldantic::FFI::Validator->new($schema->(sub (@) { die $object }));
    ref_is dies { $raising->validate([1]) }, $object;
    my $invalid = Perldantic::FFI::Validator->new({type => 'int'});
    my $nested = Perldantic::FFI::Validator->new($schema->(sub (@) { $invalid->validate('x') }));
    isa_ok dies { $nested->validate([1]) }, ['Perldantic::ValidationError'], 'validation errors too';
};

subtest 'functions live as long as their validators' => sub {
    my $offset = 1;
    # a closure: a sub that captures nothing is shared by Perl and never freed
    my $v = compile(function_schema(plain => sub ($value) { $value + $offset }));
    is $v->validate(1), 2;
    my $sub = $v->{functions}[0];
    weaken $sub;
    ok $sub, 'kept by the validator';
    undef $v;
    ok !$sub, 'released with it';
};

done_testing;
