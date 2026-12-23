package Perldantic::FFI;

use v5.36;
use Carp ();
use Encode ();
use FFI::Platypus 2.00;
use FFI::Platypus::Buffer qw(scalar_to_buffer);
use Scalar::Util qw(blessed);

use Perldantic::Error;
use Perldantic::GetJsonSchemaHandler;
use Perldantic::Info;
use Perldantic::Wire;

our $VERSION = '0.01';

my $ffi = FFI::Platypus->new(api => 2, lang => 'Rust');
# The shared library belongs to the Perldantic distribution, not to this package.
$ffi->bundle('Perldantic');

$ffi->attach([pd_version => 'version'] => [] => 'string');
$ffi->attach([pd_validator_new => '_validator_new'] => ['string', 'string', 'opaque*'] => 'opaque');
$ffi->attach([pd_validator_free => '_validator_free'] => ['opaque'] => 'void');
$ffi->attach([pd_validator_validate => '_validator_validate'] => ['opaque', 'string', 'string'] => 'opaque');
$ffi->attach(
    [pd_validator_validate_json => '_validator_validate_json'] => ['opaque', 'opaque', 'usize', 'string'] =>
        'opaque');
$ffi->attach([pd_serializer_new => '_serializer_new'] => ['string', 'string', 'opaque*'] => 'opaque');
$ffi->attach([pd_serializer_free => '_serializer_free'] => ['opaque'] => 'void');
$ffi->attach([pd_serializer_to_data => '_serializer_to_data'] => ['opaque', 'string', 'string'] => 'opaque');
$ffi->attach([pd_serializer_to_json => '_serializer_to_json'] => ['opaque', 'string', 'string'] => 'opaque');
$ffi->attach([pd_json_schema => '_json_schema'] => ['string', 'string', 'string'] => 'opaque');
$ffi->attach([pd_url_parts => '_url_parts'] => ['string'] => 'opaque');
$ffi->attach([pd_string_free => '_string_free'] => ['opaque'] => 'void');
# The binary transport (ffi/src/binary.rs), used when the native encoder is built.
for my $name (qw(validator_validate validator_check serializer_to_data serializer_to_json)) {
    $ffi->attach(["pd_${name}_binary" => "_${name}_binary"] => ['opaque', 'opaque', 'usize', 'string', 'usize*'] =>
            'opaque');
}
$ffi->attach([pd_buffer_free => '_buffer_free'] => ['opaque', 'usize'] => 'void');
$ffi->attach(
    [pd_validator_validate_json_lazy => '_validator_validate_json_lazy'] =>
        ['opaque', 'opaque', 'usize', 'string', 'usize*'] => 'opaque');
$ffi->attach([pd_lazy_live => '_lazy_live'] => [] => 'usize');
# Validation reads Perl data in place, and lazy objects read the core's models (Perldantic.xs
# calls these exports itself).
Perldantic::XS::bind_core(map { $ffi->find_symbol($_) } qw(pd_validator_validate_host pd_validator_check_host
    pd_validator_validate_host_lazy pd_buffer_free pd_lazy_contents pd_lazy_clone pd_lazy_release))
    if $Perldantic::Wire::XS;
$ffi->type('(uint64,string,opaque)->void' => 'pd_host_callback');
$ffi->attach([pd_set_host_callback => '_set_host_callback'] => ['pd_host_callback'] => 'void');
$ffi->attach([pd_host_reply => '_host_reply'] => ['opaque', 'string'] => 'void');
$ffi->attach([pd_validator_handler_call => '_validator_handler_call'] => ['opaque', 'string', 'string'] => 'opaque');
$ffi->attach([pd_serializer_handler_call => '_serializer_handler_call'] => ['opaque', 'string', 'string'] => 'opaque');
$ffi->attach([pd_json_schema_handler_call => '_json_schema_handler_call'] => ['opaque', 'string'] => 'opaque');
$ffi->attach(
    [pd_json_schema_handler_resolve_ref => '_json_schema_handler_resolve_ref'] => ['opaque', 'string'] => 'opaque');

# Options the core takes as booleans; Perl callers pass any truth value.
my %FLAG = map { $_ => 1 } qw(
    strict from_attributes by_alias by_name exclude_unset exclude_defaults exclude_none
    serialize_as_any round_trip ensure_ascii
);
# Options that are a boolean or one of a few words.
my %FLAG_OR_WORD = (
    allow_partial => {map { $_ => 1 } qw(off on trailing-strings)},
    warnings      => {map { $_ => 1 } qw(none warn error)},
);

# pydantic's include/exclude filters in Perl terms: true leaves become `True`, integer-like keys
# become list indices, and arrays of names become sets.
sub _filter ($filter) {
    if (ref $filter eq 'HASH') {
        return Perldantic::Wire::ordered(map { (/\A-?[0-9]+\z/ ? 0 + $_ : $_) => _filter($filter->{$_}) } sort keys %$filter);
    }
    return Perldantic::Wire::set(map { /\A-?[0-9]+\z/ ? 0 + $_ : $_ } @$filter) if ref $filter eq 'ARRAY';
    return $filter if ref $filter || !defined $filter;
    return $filter ? !!1 : !!0;
}

sub _options ($options) {
    return undef if !defined $options;
    Perldantic::UsageError->throw(message => 'Options must be a hash reference')
        if ref $options ne 'HASH';
    my %wire;
    for my $name (keys %$options) {
        my $value = $options->{$name};
        if (defined $value && !ref $value
            && ($FLAG{$name} || ($FLAG_OR_WORD{$name} && !$FLAG_OR_WORD{$name}{$value})))
        {
            $value = $value ? !!1 : !!0;
        }
        $value = _filter($value) if $name eq 'include' || $name eq 'exclude';
        $wire{$name} = $value;
    }
    return Perldantic::Wire::encode(\%wire);
}

sub _optional ($value) {
    return defined $value ? Perldantic::Wire::encode($value) : undef;
}

# Take ownership of a result envelope: copy it out, free it and decode it.
sub _envelope ($ptr) {
    Perldantic::InternalError->throw(message => 'The core returned no result') if !$ptr;
    my $json = $ffi->cast(opaque => string => $ptr);
    _string_free($ptr);
    return Perldantic::Wire::decode($json);
}

# ---- functions in schemas ------------------------------------------------------------------
#
# The core calls Perl functions (code references in schemas, see Perldantic::Wire) through one
# callback. Exceptions a function raises that are not validation failures reach the caller of
# the core unchanged: they wait here, by id, until the core reports them back.

my %EXCEPTION;
my $LAST_EXCEPTION_ID = 0;
# How many calls into the core are running; exceptions left over when the outermost one ends
# were swallowed by the core (e.g. turned into a serialization error).
our $DEPTH = 0;

# A validator function that dies with a string reports a value error with that message.
sub _error_message ($text) {
    return $text =~ s/ at \S.* line \d+\.?\n\z//sr =~ s/\n\z//r;
}

# What the function raised, as the core's reply.
sub _host_error ($error) {
    my %reply;
    if (!ref $error) {
        %reply = (kind => 'value', message => _error_message($error));
    } elsif (blessed $error && $error->isa('Perldantic::ValidationError')) {
        %reply = (kind => 'validation', title => $error->title, errors => $error->errors);
    } elsif (blessed $error && $error->isa('Perldantic::CustomError')) {
        %reply = (kind => 'custom', error_type => $error->type, message_template => $error->message, context => $error->context);
    } elsif (blessed $error && $error->isa('Perldantic::KnownError')) {
        %reply = (kind => 'known', error_type => $error->type, context => $error->context);
    } elsif (blessed $error && $error->isa('Perldantic::Omit')) {
        %reply = (kind => 'omit');
    } elsif (blessed $error && $error->isa('Perldantic::UseDefault')) {
        %reply = (kind => 'use_default');
    } elsif (blessed $error && $error->isa('Perldantic::SerializationError')) {
        my $unexpected = ($error->type // '') eq 'PydanticSerializationUnexpectedValue';
        %reply = (kind => $unexpected ? 'unexpected_value' : 'serialization', message => $error->message);
    } else {
        return _passed_through($error);
    }
    return Perldantic::Wire::encode({error => \%reply});
}

# An exception the core hands back unchanged, raised again once the call into the core returns.
sub _passed_through ($error) {
    my $id = ++$LAST_EXCEPTION_ID;
    $EXCEPTION{$id} = $error;
    return Perldantic::Wire::encode({error => {kind => 'other', message => _error_message("$error"), id => $id}});
}

# A handler for the duration of one wrap call: it validates or serializes with the wrapped
# schema, and refuses to run once the call is over (the core's handler is gone by then).
sub _handler ($call, $address, $alive) {
    return sub ($value, $where = undef) {
        Perldantic::UsageError->throw(message => 'A handler can only be called while its function runs')
            if !$$alive;
        my $result = _unwrap(_envelope($call->(
            $address, Perldantic::Wire::encode($value), defined $where ? Perldantic::Wire::encode($where) : undef)));
        return $result->{ok};
    };
}

# The handler of a JSON Schema function, for the duration of its call.
sub _json_schema_handler ($address, $mode, $alive) {
    my $run = sub ($call, $value) {
        Perldantic::UsageError->throw(message => 'A handler can only be called while its function runs')
            if !$$alive;
        return _unwrap(_envelope($call->($address, Perldantic::Wire::encode($value))))->{ok};
    };
    return Perldantic::GetJsonSchemaHandler->_new(
        mode     => $mode,
        generate => sub ($schema) { $run->(\&_json_schema_handler_call, $schema) },
        resolve  => sub ($json_schema) { $run->(\&_json_schema_handler_resolve_ref, $json_schema) },
    );
}

sub _info ($class, $info) {
    return () if !defined $info;
    return $class->new(%$info);
}

# Run the function the core called; returns the reply.
sub _host_call ($id, $json) {
    my $function = Perldantic::Wire::function($id)
        // Perldantic::InternalError->throw(message => "The core called function $id, which no longer exists");
    my $call = Perldantic::Wire::decode($json);
    my $kind = $call->{call};
    my $alive = 1;
    my @args;
    if ($kind eq 'validate') {
        @args = ($call->{input}, _info('Perldantic::ValidationInfo', $call->{info}));
    } elsif ($kind eq 'validate_wrap') {
        @args = ($call->{input}, _handler(\&_validator_handler_call, $call->{handler}, \$alive),
            _info('Perldantic::ValidationInfo', $call->{info}));
    } elsif ($kind eq 'property') {
        @args = ($call->{model}, $call->{name});
    } elsif ($kind eq 'serialize') {
        @args = ((defined $call->{model} ? $call->{model} : ()), $call->{value},
            _info('Perldantic::SerializationInfo', $call->{info}));
    } elsif ($kind eq 'call') {
        # positional arguments, then named ones as pairs, as Perl subs take them
        @args = (@{$call->{args}}, %{$call->{kwargs}});
    } elsif ($kind eq 'serialize_wrap') {
        @args = ((defined $call->{model} ? $call->{model} : ()), $call->{value},
            _handler(\&_serializer_handler_call, $call->{handler}, \$alive),
            _info('Perldantic::SerializationInfo', $call->{info}));
    } elsif ($kind eq 'json_schema') {
        @args = ($call->{schema}, _json_schema_handler($call->{handler}, $call->{mode}, \$alive));
    } elsif ($kind eq 'json_schema_extra') {
        # the function changes the schema in place, as in pydantic
        @args = ($call->{json_schema}, (defined $call->{class} ? $call->{class} : ()));
    } else {
        Perldantic::InternalError->throw(message => "Unknown call `$kind` from the core");
    }
    my $result = eval { $function->(@args) };
    my $error = $@;
    $alive = 0;
    # what a called function or a JSON Schema function raises is no validation failure: it
    # reaches the caller as it is
    return _passed_through($error) if $error && ($kind eq 'call' || $kind =~ /\Ajson_schema/);
    die $error if $error;
    $result = $args[0] if $kind eq 'json_schema_extra';
    return '{"ok":' . Perldantic::Wire::encode($result) . '}';
}

# The callback must always reply and never die: dying would unwind through Rust.
my $CALLBACK = $ffi->closure(sub ($id, $json, $reply) {
    my $answer = eval { _host_call($id, $json) };
    if (!defined $answer) {
        my $error = $@;
        $answer = eval { _host_error($error) };
    }
    $answer //= '{"error":{"kind":"value","message":"The error of a Perl function could not be reported"}}';
    _host_reply($reply, $answer);
});
$CALLBACK->sticky;
_set_host_callback($CALLBACK);

# _enter around _validate_in_place, in one step: validation is the call made most often, and
# small inputs (the arguments of a sub) spend more time in these layers than in the core.
sub _validate_now ($handle, $input, $options, $mode) {
    local $DEPTH = $DEPTH + 1;
    my (@result, $result, $error);
    # as _validate_in_place: failing to encode the input is an internal error unless Perldantic
    # raised it; what the result holds (exceptions of functions included) is raised as it is
    if (!eval {
        @result = Perldantic::XS::validate_host($handle, $input, defined $options ? _options($options) : undef,
            \&Perldantic::Wire::_emit, \&Perldantic::Wire::decode, $mode);
        1;
    }) {
        my $e = $@;
        $error = blessed $e && $e->isa('Perldantic::Error') ? $e
            : Perldantic::InternalError->new(message => "Cannot encode a value for the core: $e", cause => $e);
    }
    elsif ($result[0] eq 'envelope') {
        eval { $result = _unwrap(Perldantic::Wire::decode($result[1]))->{ok}; 1 } or $error = $@;
    }
    else {
        $result = $result[1];
    }
    %EXCEPTION = () if $DEPTH == 1;
    die $error if defined $error;
    return $result;
}

# Run a call into the core from Perl (not from a function the core called).
sub _enter ($body) {
    local $DEPTH = $DEPTH + 1;
    my ($result, $error);
    eval { $result = $body->(); 1 } or $error = $@;
    %EXCEPTION = () if $DEPTH == 1;
    die $error if defined $error;
    return $result;
}

# The `ok` value of an envelope, or die with the error it holds.
sub _unwrap ($envelope) {
    return $envelope if exists $envelope->{ok};
    if (my $error = $envelope->{validation_error}) {
        Perldantic::ValidationError->throw(%$error);
    }
    my $error = $envelope->{error} // {message => 'Malformed result from the core'};
    if (($error->{type} // '') eq 'HostException' && defined $error->{id}) {
        # a function's own exception, raised again unchanged
        my $exception = delete $EXCEPTION{$error->{id}};
        die $exception if defined $exception;
    }
    die Perldantic::Error->from_core($error);
}

# What a validation of Perl data returns (Perldantic.xs, validate_host).
use constant {MODE_BUILD => 0, MODE_CHECK => 1, MODE_LAZY => 2};

# Validate Perl data read in place by the core (Perldantic.xs, ffi/src/host_input.rs); returns
# the result as _binary_call does. `$mode` is MODE_BUILD, MODE_CHECK (only whether the input is valid) or
# MODE_LAZY (models as lazy objects).
sub _validate_in_place ($handle, $input, $options, $mode) {
    my @result = eval {
        Perldantic::XS::validate_host($handle, $input, _options($options), \&Perldantic::Wire::_emit,
            \&Perldantic::Wire::decode, $mode);
    };
    if (!@result) {
        my $e = $@;
        die $e if blessed $e && $e->isa('Perldantic::Error');
        Perldantic::InternalError->throw(message => "Cannot encode a value for the core: $e", cause => $e);
    }
    return _unwrap(Perldantic::Wire::decode($result[1])) if $result[0] eq 'envelope';
    return {ok => $result[1], warning => $result[2]};
}

# Call a binary export: the value goes in and the result comes back in the binary wire format.
# Returns the result and the serializer's warning; errors die as with the JSON exports.
sub _binary_call ($function, $handle, $value, $options) {
    my $input = Perldantic::Wire::encode_binary($value);
    my ($address, $size) = scalar_to_buffer($input);
    my $len;
    return _take_buffer($function->($handle, $address, $size, _options($options), \$len), $len);
}

# The result of a binary export from its buffer, which is released.
sub _take_buffer ($buffer, $len) {
    Perldantic::InternalError->throw(message => 'The core returned no result') if !$buffer;
    my @result = eval { Perldantic::XS::decode_result($buffer, $len, \&Perldantic::Wire::decode) };
    my $error = $@;
    _buffer_free($buffer, $len);
    Perldantic::InternalError->throw(message => "Malformed result from the core: $error", cause => $error)
        if !@result;
    return _unwrap(Perldantic::Wire::decode($result[1])) if $result[0] eq 'envelope';
    return {ok => $result[1], warning => $result[2]};
}

sub _compile ($new, $schema, $config) {
    my $error;
    my $handle = $new->(Perldantic::Wire::encode($schema), _optional($config), \$error);
    return $handle if $handle;
    _unwrap(_envelope($error));
    Perldantic::InternalError->throw(message => 'The core returned neither a handle nor an error');
}

sub json_schema ($schema, $config = undef, $options = undef) {
    # functions in the schema may run, and their exceptions come back
    my $result = _enter(sub {
        _unwrap(_envelope(_json_schema(Perldantic::Wire::encode($schema), _optional($config), _options($options))));
    });
    Carp::carp($_) for @{$result->{warnings} // []};
    return $result->{ok};
}

# The accessors of a Perldantic::Url or Perldantic::MultiHostUrl, as pydantic computes them.
sub url_parts ($url) {
    return _unwrap(_envelope(_url_parts(Perldantic::Wire::encode($url))))->{ok};
}

package Perldantic::FFI::Validator {

    sub new ($class, $schema, $config = undef) {
        # the validator keeps the functions its schema holds alive
        local $Perldantic::Wire::COLLECT = 1;
        local (@Perldantic::Wire::FUNCTIONS, @Perldantic::Wire::OBJECTS);
        my $handle = Perldantic::FFI::_compile(\&Perldantic::FFI::_validator_new, $schema, $config);
        return bless {
            handle    => $handle,
            functions => [@Perldantic::Wire::FUNCTIONS],
            objects   => [@Perldantic::Wire::OBJECTS],
        }, $class;
    }

    # `$lazy` asks for lazy model objects, which need the native part.
    sub validate ($self, $input, $options = undef, $lazy = 0) {
        return Perldantic::FFI::_validate_now($self->{handle}, $input, $options,
            $lazy ? Perldantic::FFI::MODE_LAZY : Perldantic::FFI::MODE_BUILD)
            if $Perldantic::Wire::XS;
        return Perldantic::FFI::_enter(sub {
            return Perldantic::FFI::_validate_in_place($self->{handle}, $input, $options,
                $lazy ? Perldantic::FFI::MODE_LAZY : Perldantic::FFI::MODE_BUILD)->{ok}
                if $Perldantic::Wire::XS;
            my $envelope = Perldantic::FFI::_envelope(Perldantic::FFI::_validator_validate(
                $self->{handle}, Perldantic::Wire::encode($input), Perldantic::FFI::_options($options)));
            return Perldantic::FFI::_unwrap($envelope)->{ok};
        });
    }

    # Whether the input is valid, without building the validated value.
    sub check ($self, $input, $options = undef) {
        return Perldantic::FFI::_enter(sub {
            return Perldantic::FFI::_validate_in_place($self->{handle}, $input, $options, Perldantic::FFI::MODE_CHECK)->{ok}
                ? !!1 : !!0
                if $Perldantic::Wire::XS;
            return !!1 if eval { $self->validate($input, $options); 1 };
            my $e = $@;
            return !!0 if Scalar::Util::blessed($e) && $e->isa('Perldantic::ValidationError');
            die $e;
        });
    }

    sub validate_json ($self, $json, $options = undef, $lazy = 0) {
        $json = Encode::encode('UTF-8', $json) if utf8::is_utf8($json);
        my ($ptr, $len) = FFI::Platypus::Buffer::scalar_to_buffer($json);
        return Perldantic::FFI::_enter(sub {
            if ($lazy && $Perldantic::Wire::XS) {
                my $size;
                my $buffer = Perldantic::FFI::_validator_validate_json_lazy($self->{handle}, $ptr, $len,
                    Perldantic::FFI::_options($options), \$size);
                return Perldantic::FFI::_take_buffer($buffer, $size)->{ok};
            }
            my $envelope = Perldantic::FFI::_envelope(Perldantic::FFI::_validator_validate_json(
                $self->{handle}, $ptr, $len, Perldantic::FFI::_options($options)));
            return Perldantic::FFI::_unwrap($envelope)->{ok};
        });
    }

    sub DESTROY ($self) {
        Perldantic::FFI::_validator_free(delete $self->{handle}) if $self->{handle};
    }
}

package Perldantic::FFI::Serializer {

    # The binary export of each JSON one.
    my %BINARY = (
        \&Perldantic::FFI::_serializer_to_data => \&Perldantic::FFI::_serializer_to_data_binary,
        \&Perldantic::FFI::_serializer_to_json => \&Perldantic::FFI::_serializer_to_json_binary,
    );

    sub new ($class, $schema, $config = undef) {
        local $Perldantic::Wire::COLLECT = 1;
        local (@Perldantic::Wire::FUNCTIONS, @Perldantic::Wire::OBJECTS);
        my $handle = Perldantic::FFI::_compile(\&Perldantic::FFI::_serializer_new, $schema, $config);
        return bless {
            handle    => $handle,
            functions => [@Perldantic::Wire::FUNCTIONS],
            objects   => [@Perldantic::Wire::OBJECTS],
        }, $class;
    }

    sub _call ($self, $function, $value, $options) {
        my $result = Perldantic::FFI::_enter(sub {
            return Perldantic::FFI::_binary_call($BINARY{$function}, $self->{handle}, $value, $options)
                if $Perldantic::Wire::XS;
            Perldantic::FFI::_unwrap(Perldantic::FFI::_envelope($function->(
                $self->{handle}, Perldantic::Wire::encode($value), Perldantic::FFI::_options($options))));
        });
        Carp::carp($result->{warning}) if defined $result->{warning};
        return $result->{ok};
    }

    sub to_perl ($self, $value, $options = undef) {
        return $self->_call(\&Perldantic::FFI::_serializer_to_data, $value, $options);
    }

    sub to_json ($self, $value, $options = undef) {
        return Encode::encode('UTF-8', $self->_call(\&Perldantic::FFI::_serializer_to_json, $value, $options));
    }

    sub DESTROY ($self) {
        Perldantic::FFI::_serializer_free(delete $self->{handle}) if $self->{handle};
    }
}

1;

__END__

=pod

=encoding UTF-8

=head1 NAME

Perldantic::FFI - low-level binding to the perldantic Rust core

=head1 SYNOPSIS

    use Perldantic::FFI;

    my $validator = Perldantic::FFI::Validator->new({type => 'int'});
    my $n = $validator->validate('42');                  # 42
    my $m = $validator->validate_json('42', {strict => 1});

    my $serializer = Perldantic::FFI::Serializer->new({type => 'list', items_schema => {type => 'int'}});
    my $json = $serializer->to_json([1, 2], {indent => 2});

    my $js = Perldantic::FFI::json_schema({type => 'int'});   # {type => 'integer'}

=head1 DESCRIPTION

A thin layer over the C ABI of F<ffi/> (see F<ffi/include/perldantic.h>). Schemas are
pydantic C<core_schema> dicts written as Perl data, values travel in the wire format of
L<Perldantic::Wire>, and options take pydantic's keyword names. Options the core expects as
booleans accept any Perl truth value.

Failures are exception objects (L<Perldantic::Error>): invalid input raises
C<Perldantic::ValidationError>, a bad schema C<Perldantic::SchemaError>, a bad option or
argument C<Perldantic::UsageError>, a serialization failure C<Perldantic::SerializationError>
and a Rust panic C<Perldantic::InternalError>. Serializer and JSON Schema warnings are emitted
with C<warn>.

=head1 Functions

Code references in a schema are functions the core calls, as pydantic calls Python callables:
validators in C<function-before>, C<function-after>, C<function-plain> and C<function-wrap>
schemas, and serializers in a schema's C<serialization> (C<function-plain> or
C<function-wrap>). They get pydantic's arguments:

=over

=item * validators: C<($input)>, wrap validators C<($input, $handler)>;

=item * serializers: C<($value)>, wrap serializers C<($value, $handler)>; field serializers
get the model first;

=item * functions with C<< type => 'with-info' >> (validators) or C<< info_arg => 1 >>
(serializers) also get an info object last (L<Perldantic::Info>);

=item * the C<function> of a C<computed-field> schema computes the field: C<($model, $name)>
(pydantic reads the property of the model object instead);

=item * the C<function> of a C<call> schema gets the arguments its C<arguments_schema>
validated: the positional ones, then the named ones as C<< name => value >> pairs. It is called
in scalar context, and whatever it raises reaches the caller unchanged, validation errors
included;

=item * C<json_schema> runs the C<pydantic_js_functions> and C<pydantic_js_annotation_functions>
in a schema's C<metadata>: C<($core_schema, $handler)>, returning the JSON Schema (see
L<Perldantic::GetJsonSchemaHandler>), and a C<pydantic_js_extra> code reference, or a
C<json_schema_extra> one in a C<model> schema's config: C<($json_schema)>, plus the class name
for the config's, which changes the JSON Schema in place. What these raise reaches the caller
unchanged.

=back

A C<$handler> runs the wrapped schema: C<< $handler->($value) >>, or with a location for its
errors (validators) or a list index or dict key that C<include> / C<exclude> apply to
(serializers) as second argument. It only works while the function runs.

Validator functions report invalid input by dying with a string (a C<value_error> with that
message) or with the classes in L<Perldantic::Error> (C<Perldantic::CustomError>,
C<Perldantic::KnownError>, C<Perldantic::Omit>, C<Perldantic::UseDefault>); a
C<Perldantic::ValidationError>, e.g. from a handler, counts as those errors. Any other exception
object ends validation and reaches the caller unchanged. A serializer function's failure is
reported as a C<Perldantic::SerializationError> (C<Error calling function `name`: ...>), as in
pydantic.

A validator or serializer keeps the functions of its schema alive.

=head1 FUNCTIONS

=head2 version

The version of the bundled Rust core.

=head2 json_schema($schema, $config = undef, \%options = undef)

The JSON Schema of a core schema, as Perl data. C<$config> applies to the whole schema (like a
C<TypeAdapter>'s config); options are C<mode>, C<by_alias>, C<ref_template> and
C<union_format>.

=head2 url_parts($url)

The accessors of a L<Perldantic::Url> or L<Perldantic::MultiHostUrl> as a hash reference,
computed by the core as pydantic's C<Url> and C<MultiHostUrl> compute them.

=head1 CLASSES

=head2 Perldantic::FFI::Validator

=over

=item new($schema, $config = undef)

Compiles a validator.

=item validate($input, \%options = undef)

pydantic's C<validate_python>: validates Perl data and returns the validated data. Options:
C<strict>, C<extra>, C<from_attributes>, C<context>, C<allow_partial>, C<by_alias>,
C<by_name>.

=item validate_json($json, \%options = undef)

pydantic's C<validate_json>: validates JSON text (bytes or a character string).

=item check($input, \%options = undef)

Whether C<$input> is valid, as a Perl boolean: C<validate> without building the validated value.
Invalid input is false, not an error; other failures (bad options, exceptions of functions in
the schema) still die.

=back

=head2 Perldantic::FFI::Serializer

=over

=item new($schema, $config = undef)

Compiles a serializer.

=item to_perl($value, \%options = undef)

Serializes to Perl data. Options: C<mode>, C<include>, C<exclude>, C<by_alias>,
C<exclude_unset>, C<exclude_defaults>, C<exclude_none>, C<serialize_as_any>, C<round_trip>,
C<warnings>. C<include> and C<exclude> take pydantic's filters in Perl terms: hashes of names with true
values (integer-like keys are list indices), or arrays of names.

=item to_json($value, \%options = undef)

Serializes to UTF-8 encoded JSON; also takes C<indent> and C<ensure_ascii>.

=back

Both classes release their Rust handle when the object is destroyed.


=head1 SEE ALSO

L<Perldantic::Wire> (how values cross to the core), L<Perldantic::TypeAdapter> and L<Perldantic::Model>
(which build core schemas for you), L<Perldantic::Error>

=cut
