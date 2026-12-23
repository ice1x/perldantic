use v5.36;
use Test2::V0;

# Perl functions that take part in JSON Schema generation: pydantic_js_functions in a core
# schema's metadata, a model class's __get_pydantic_json_schema__, and json_schema_extra
# functions (in metadata, or in model_config).

use Perldantic::FFI;
use Perldantic::Error;

sub json_schema ($schema, %options) { Perldantic::FFI::json_schema($schema, undef, \%options) }

sub with_functions ($schema, @functions) { +{%$schema, metadata => {pydantic_js_functions => \@functions}} }

# A list of Things, defined once; the reference carries `$metadata`.
sub things ($metadata) {
    return {
        type        => 'definitions',
        schema      => {type => 'list', items_schema => {type => 'definition-ref', schema_ref => 'Thing', metadata => $metadata}},
        definitions => [{type => 'int', ref => 'Thing'}],
    };
}

subtest 'a function changes what its handler generates' => sub {
    my $examples = sub ($schema, $handler) {
        my $json_schema = $handler->($schema);
        $json_schema->{examples} = [1, 2];
        return $json_schema;
    };
    is json_schema(with_functions({type => 'int'}, $examples)), {type => 'integer', examples => [1, 2]};

    # later functions wrap earlier ones
    my $set = sub ($value) {
        sub ($schema, $handler) { +{%{$handler->($schema)}, label => $value} }
    };
    is json_schema(with_functions({type => 'int'}, $set->('first'), $set->('second'))),
        {type => 'integer', label => 'second'};

    # a function need not call its handler, or may call it with another schema
    is json_schema(with_functions({type => 'int'}, sub { +{type => 'string'} })), {type => 'string'};
    is json_schema(with_functions({type => 'int'}, sub ($schema, $handler) { $handler->({type => 'bool'}) })),
        {type => 'boolean'};
};

subtest 'the handler knows the mode and resolves references' => sub {
    my $mode = sub ($schema, $handler) { +{%{$handler->($schema)}, description => $handler->mode} };
    is json_schema(with_functions({type => 'int'}, $mode), mode => 'serialization'),
        {type => 'integer', description => 'serialization'};
    is json_schema(with_functions({type => 'int'}, $mode)), {type => 'integer', description => 'validation'};

    my $resolved = sub ($schema, $handler) {
        my $definition = $handler->resolve_ref_schema($handler->($schema));
        $definition->{examples} = [7];
        return $definition;
    };
    is json_schema(things({pydantic_js_functions => [$resolved]})),
        {type => 'array', items => {type => 'integer', examples => [7]}};
    is json_schema(things({pydantic_js_annotation_functions => [$resolved]})),
        {type => 'array', items => {type => 'integer', examples => [7]}};

    # keys next to a reference go into the definition
    my $titled = sub ($schema, $handler) { +{%{$handler->($schema)}, title => 'Thing'} };
    is json_schema(things({pydantic_js_functions => [$titled]})),
        {type => 'array', items => {type => 'integer', title => 'Thing'}};

    my $nowhere = sub ($schema, $handler) { $handler->resolve_ref_schema({'$ref' => '#/$defs/Nope'}) };
    my $e = dies { json_schema(with_functions({type => 'int'}, $nowhere)) };
    isa_ok $e, 'Perldantic::Error';
    like $e->message, qr{\$defs/Nope};
};

subtest 'what functions and handlers raise reaches the caller' => sub {
    my $e = dies { json_schema(with_functions({type => 'int'}, sub { die "no schema today\n" })) };
    is $e, "no schema today\n", 'a string, unchanged';
    my $error = bless {}, 'My::Error';
    $e = dies { json_schema(with_functions({type => 'int'}, sub { die $error })) };
    ref_is $e, $error, 'an object, unchanged';

    # what the handler raises can be caught, or left to reach the caller
    my $invalid = sub ($schema, $handler) { $handler->({type => 'is-instance', cls => 'Path'}) };
    $e = dies { json_schema(with_functions({type => 'int'}, $invalid)) };
    isa_ok $e, 'Perldantic::SchemaError';
    like $e->message, qr/Cannot generate a JsonSchema for core_schema.IsInstanceSchema/;
    my $recovering = sub ($schema, $handler) {
        return eval { $invalid->($schema, $handler) } // {%{$handler->($schema)}, description => 'fallback'};
    };
    is json_schema(with_functions({type => 'int'}, $recovering)), {type => 'integer', description => 'fallback'};

    # a function the handler runs may die too
    my $dies = sub { die $error };
    my $outer = sub ($schema, $handler) { $handler->($schema) };
    $e = dies { json_schema({type => 'int', metadata => {pydantic_js_functions => [$dies, $outer]}}) };
    ref_is $e, $error, 'through the handler, unchanged';
};

subtest 'handlers only work while their function runs' => sub {
    my $kept;
    json_schema(with_functions({type => 'int'}, sub ($schema, $handler) { $kept = $handler; $handler->($schema) }));
    my $e = dies { $kept->({type => 'int'}) };
    isa_ok $e, 'Perldantic::UsageError';
    $e = dies { $kept->resolve_ref_schema({}) };
    isa_ok $e, 'Perldantic::UsageError';
};

subtest 'json_schema_extra functions change the schema in place' => sub {
    my $extra = sub ($json_schema, @) { $json_schema->{'x-extra'} = 1; return 'ignored' };
    is json_schema({type => 'int', metadata => {pydantic_js_extra => $extra}}), {type => 'integer', 'x-extra' => 1};
};

package Ticket {
    use Perldantic;

    has title => (is => 'ro', isa => Str, required => 1);
    has owner => (is => 'ro', isa => 'Person');

    model_config json_schema_extra => sub ($json_schema, $class) {
        $json_schema->{'x-class'} = $class;
        delete $json_schema->{required};
    };
}

package Person {
    use Perldantic;

    has name => (is => 'ro', isa => Str, required => 1);

    sub __get_pydantic_json_schema__ ($class, $core_schema, $handler) {
        my $json_schema = $handler->resolve_ref_schema($handler->($core_schema));
        $json_schema->{examples} = [{name => 'Ada'}];
        return $json_schema;
    }
}

subtest 'models customise their JSON Schema' => sub {
    is Person->model_json_schema, {
        type       => 'object',
        title      => 'Person',
        properties => {name => {type => 'string', title => 'Name'}},
        required   => ['name'],
        examples   => [{name => 'Ada'}],
    };
    my $schema = Ticket->model_json_schema;
    is $schema->{'x-class'}, 'Ticket', 'json_schema_extra gets the class';
    ok !exists $schema->{required}, 'and changes the schema in place';
    is $schema->{'$defs'}{Person}{examples}, [{name => 'Ada'}], 'a referenced model keeps its hook';
    # validation is unaffected
    is(Ticket->new(title => 'Crash', owner => {name => 'Ada'})->owner->name, 'Ada');
};

done_testing;
